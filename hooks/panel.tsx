import { atom, read, update } from 'claude-code'
import type { EngineInterface, Register, UiOpenResult } from 'claude-code'

import type { Asking, Epic, Follow, Item, Question } from '../types'
import { drawAgents, hearAnswer, hearEnd, hearStart, look as lookForAgents, refuseWhenBroken, startWithOrder } from './agents'
import { drawCall, drawResult, inWords, remember } from './answers'
import { NEXT_CALL, hear as hearMessage, markAfterClear, passOnFill, take, turnEnded } from './clear'
import { offTheCopy } from './copy'
import { BOARD, SETTINGS, inheritedCopy, isPerson, openWindow, program, replyOf, start as startItem, submit, tell, tellFirstLines, whyBroken, whyFailed, type Asked, type Reply } from './program'
import { RELEASE, closeRelease, drawRelease, ended, followRelease, isOnItsWay, look, openRelease, showRelease, takeNews, toRunAgain, type Following } from './release'
import { pastFirst, remind } from './reminder'
import { drawSettings, hearKeys, leaveText, openSettings, showChanged, takeKey } from './settings'
import { height, shorten } from './text'

const PANE = 'ask'
const TOOL = 'mcp__cadence__ask'
const RELEASE_TOOL = 'mcp__cadence__release'
const LETTERS = 'abcdefghij'

// The commands code answers, and what the program calls each.
const PROGRAMS = { 'cadence:cad-agile': 'cad-agile', 'cadence:cad-backlog': 'cad-backlog', 'cadence:cad-config': 'cad-config', 'cadence:cad-next': 'cad-next', 'cadence:cad-release': 'cad-release' }

// Switched off when it's installed too: Cadence 7 does Headroom's job itself, and Headroom is for the older versions.
const HEADROOM = 'headroom'

const asking = atom({ plugin: 'cadence', key: 'asking' } as const, null)
const current = atom({ plugin: 'cadence', key: 'current' } as const, 0)
const typing = atom({ plugin: 'cadence', key: 'typing' } as const, false)
const saved = atom({ plugin: 'cadence', key: 'saved' } as const, false)
const missing = atom({ plugin: 'cadence', key: 'missing' } as const, false)
// What closing would lose, while the panel asks about it.
const leaving = atom({ plugin: 'cadence', key: 'leaving' } as const, '')
// What's in the text box and not saved.
const unsent = atom({ plugin: 'cadence', key: 'unsent' } as const, '')
const board = atom({ plugin: 'cadence', key: 'board' } as const, { items: [], epics: [], canStart: false, count: 0, said: '', isRefused: false })
const wheel = atom({ plugin: 'cadence', key: 'wheel' } as const, 0)

// The waiting call reads its answers here: its own $.state reads stay as they were when it started.
let latest: Asking | null = null

// True from a message sent on the phone until something is typed in the terminal.
let isRemote = false

// Whether the keyboard is in the text box, for when one is open. ui.key doesn't say which element has it.
let isInText = true

// The element the keyboard was last on in the panel, so opening it again can put it back.
let held = ''

// Whether the backlog's window is open but out of the full seat, where its list can get old.
let isAway = false

// The run of a typed command that has the panel, when code opened it and not the tool.
// `follow` is there once a release is out, for the question that's left.
type Run = { name: string; typed: string; answers: Record<string, string>; unsaved: string; isRunning: boolean; talk: string; startedAt: number; follow?: Follow }
let ours: Run | null = null

const inPanel = ({ name }: Run) =>
  'The questions of /' + name + ' are open in the panel, and the user answers them there. Don\'t start /' + name + ', ask its questions or save anything for it.'

const dropped = ({ unsaved }: Run) => 'The panel was closed, so ' + unsaved + '.'

const CLOSED_UNSAVED =
  'The panel was closed. Nothing from it was saved. What was saved earlier stays saved. Stop here: don\'t ask again or call the program.'

const BUSY = 'The panel is open with questions. Finish them or close it, then type this again. Nothing on this line was saved.'

const BOX =
  'with AskUserQuestion, and send no second notification. Ask any typed question in plain text at the end of the turn.'

const notOpened = (reason: string) => 'The panel could not open here: ' + reason + ' The user has not seen the questions. Ask them ' + BOX

const details = (q: Question) => [q.reasons, q.downside && '**Downside:** ' + q.downside].filter(Boolean).join('\n\n')

// The schema can't say these, because they depend on the kind of question.
const problem = (q: Asked) => {
  if (q.none && !q.choices?.includes(q.none)) return 'names a none choice that is missing from its choices'
  if (!q.choices?.length) return ''
  const most = q.several ? 10 : 4
  if (q.choices.length < 2 || q.choices.length > most) return 'needs two to ' + most + ' choices'
  if ((!q.several || q.recommended?.length) && !(q.reasons && q.downside)) return 'needs the reasons and the downside of what you recommend'
  return ''
}

// The program seals its questions with the same sum, hash_of in round.rs, so change them together.
const sealOf = (questions: Asked[]) => {
  const text = JSON.stringify(questions.map(q => [q.name, q.ask]))
  let sum = 0x811c9dc5
  for (let i = 0; i < text.length; i += 1) sum = Math.imul(sum ^ text.charCodeAt(i), 0x01000193)
  return (sum >>> 0).toString(16).padStart(8, '0')
}

const above = (all: Asking) => [all.trouble, all.note].filter((text): text is string => Boolean(text))

// The row of buttons at its widest. It takes a second line in a narrow panel.
const BUTTONS = '[ Back ]  [ Next ]  [ Talk to Claude about it ]  ✓ Answered'

// The rows the tallest question takes, with a blank line after each part.
const tallest = (all: Asking, columns: number) =>
  Math.max(...all.questions.map(q =>
    [...above(all), all.title, q.ask, details(q), ...q.choices, 'Something else', BUTTONS, 'keys']
      // Marks and notes join these texts, so they get three quarters of each line.
      .reduce((sum, part) => sum + height(part, Math.floor(columns * 0.75)) + 1, all.questions.length)))

// Every open sets all of this again, so coming back from the prompt has to pass the same.
// The engine doesn't get to close it on Escape, because that has to ask first when there's something to lose.
const pane = (all: Asking) => ({ id: PANE, title: all.title, focus: true, rows: tallest(all, 80) } as const)

const unanswered = (title: string, questions: Asked[]): Asking => ({
  title,
  questions: questions.map(q => ({
    ...q, choices: q.choices ?? [], recommended: q.several ? (q.recommended ?? []) : (q.choices ?? []).slice(0, 1), picks: [], status: 'open', answer: '',
  })),
})

// The windows that keep the question panel away while they're open, and what's said about each.
const WINDOWS = { [BOARD]: 'The backlog is open in a full window.', [SETTINGS]: 'The settings are open in a panel.' }

async function openWindows($: EngineInterface): Promise<(keyof typeof WINDOWS)[]> {
  const open = (await $.ui.panes()).map(pane => pane.id)
  return (Object.keys(WINDOWS) as (keyof typeof WINDOWS)[]).filter(id => open.includes(id))
}

async function isOpen($: EngineInterface): Promise<boolean> {
  return (await $.ui.panes()).some(open => open.id === PANE)
}

// The ui.focus hook hears the user's moves but not this one, so it's noted here too.
async function focus($: EngineInterface, key: string): Promise<void> {
  isInText = key.startsWith('text-')
  held = key
  await $.ui.focus({ requestId: PANE, key })
}

// Opening it again lands on the first choice, where an Enter would pick it.
async function reopen($: EngineInterface, all: Asking): Promise<void> {
  const was = held
  await $.ui.open(pane(all))
  if (was) await focus($, was)
}

async function change($: EngineInterface, index: number, next: Partial<Question>): Promise<void> {
  await update($, asking, all => all && { ...all, questions: all.questions.map((q, i) => (i === index ? { ...q, ...next } : q)) })
  latest = await read($, asking)
  await update($, leaving, () => '')
}

async function save($: EngineInterface, index: number, text: string): Promise<void> {
  const q = latest?.questions[index]
  const isMissing = text.trim() === '' && Boolean(q?.required || q?.choices.length)
  await update($, missing, () => isMissing)
  if (isMissing) return
  await change($, index, { status: 'done', answer: text.trim() })
  await update($, unsent, () => '')
  await update($, typing, () => false)
  await update($, saved, () => true)
  await focus($, 'next')
}

async function tick($: EngineInterface, index: number, choice: string): Promise<void> {
  const q = latest?.questions[index]
  if (!q) return
  const isTicked = (other: string) =>
    other === choice ? !q.picks.includes(choice) : q.picks.includes(other) && (other === q.none) === (choice === q.none)
  await change($, index, { picks: q.choices.filter(isTicked), status: 'open', answer: '' })
}

async function show($: EngineInterface, index: number): Promise<void> {
  const q = latest?.questions[index]
  await update($, typing, () => q?.choices.length === 0 && q.status === 'open')
  await update($, saved, () => false)
  await update($, missing, () => false)
  await update($, leaving, () => '')
  await update($, unsent, () => '')
  await update($, current, () => index)
  // The scrolled part stays where the last question left it. It's only the view, so a failure stops nothing.
  await $.ui.scroll({ in: PANE, to: 'start' }).catch(() => {})
}

async function go($: EngineInterface, index: number): Promise<void> {
  await show($, index)
  const q = latest?.questions[index]
  await focus($, q?.choices.length ? 'choice-0' : q?.status === 'done' ? 'own' : 'text-' + index)
}

async function type($: EngineInterface, index: number): Promise<void> {
  await update($, saved, () => false)
  await update($, typing, () => true)
  await focus($, 'text-' + index)
}

const withFinished = (run: Run) =>
  ({ ...run.answers, ...Object.fromEntries((latest?.questions ?? []).filter(q => q.status === 'done').map(q => [q.name, q.answer])) })

// A press only gets ten seconds, so nothing awaits this from one.
async function round($: EngineInterface, run: Run): Promise<void> {
  if (run.isRunning) return
  run.isRunning = true
  const before = latest
  run.answers = withFinished(run)
  const isRelease = run.name === 'cad-release'
  // one that's out has nothing left for the release panel
  const hasReleasePanel = isRelease && !run.follow
  try {
    // behind the question and inside the press that answers it, so it's drawn at any width
    if (hasReleasePanel && before) await openRelease($, run.answers.Version ?? run.typed, run.startedAt)
    await update($, asking, () => null)
    const reply = await program($, run.name, 'panel', { typed: run.typed, ...(before ? { answers: run.answers } : {}), ...(run.follow ? { follow: run.follow } : {}) })
    tell($, reply.saved ?? '')
    // closed again before the question is, when there's nothing to follow after all
    if (hasReleasePanel) await (isOnItsWay(reply) ? follow($, run.typed, run.startedAt, reply) : closeRelease($))
    run.unsaved = reply.unsaved ?? run.unsaved
    const all = reply.ask
      ? { ...unanswered(reply.ask.title, reply.ask.questions), note: reply.missing }
      : !reply.ok && before ? { ...before, trouble: whyFailed(reply) } : null
    if (!all) {
      ours = null
      await $.ui.close({ id: PANE })
      // an ending that comes after a question is in here
      tell($, reply.ok ? reply.text ?? '' : whyFailed(reply))
      if (isRelease && !isOnItsWay(reply)) await ended($, run.answers.Version ?? run.typed, reply)
      return
    }
    // out, with a question: what was said so far is for Claude too
    if (isRelease && reply.follow?.is_out) {
      run.follow = reply.follow
      await ended($, run.answers.Version ?? run.typed, reply)
    }
    latest = all
    const index = reply.ok ? 0 : await read($, current)
    await show($, index)
    await update($, asking, () => all)
    await $.ui.open(pane(all))
    if (reply.ok) await go($, 0)
    else await focus($, 'next')
  } finally {
    run.isRunning = false
  }
}

async function start($: EngineInterface, name: string, typed: string, { title = '', unsaved = '', follow }: Reply, startedAt: number): Promise<boolean> {
  const run: Run = { name, typed, answers: {}, unsaved, isRunning: false, talk: '', startedAt, follow }
  ours = run
  latest = null
  await update($, asking, () => null)
  const opened = await $.ui.open({ id: PANE, title, focus: true })
  if (opened.isPlaced) {
    if (ours === run) void round($, run)
    return true
  }
  ours = null
  await $.ui.close({ id: PANE })
  return false
}

async function hasBox($: EngineInterface): Promise<boolean> {
  return (await $.tool.list()).some(tool => tool.name === 'AskUserQuestion')
}

async function handOver($: EngineInterface, call: 'box' | 'print', why: string, { name, typed, answers, follow }: Pick<Run, 'name' | 'typed' | 'answers' | 'follow'>): Promise<string> {
  const workflow = await $.fs.read($.plugin.root + '/cadence-core/workflows/agile.md')
  return [
    why,
    workflow.replaceAll('${CLAUDE_PLUGIN_ROOT}', () => $.plugin.root).replace("<command> <call> <<'", () => name + ' ' + call + " <<'").replace('`$ARGUMENTS`', () => 'the one below'),
    'What they typed and the answers so far: ' + JSON.stringify({ typed, ...(follow ? { follow } : {}), ...(Object.keys(answers).length > 0 ? { answers } : {}) }),
  ].join('\n\n')
}

// A release is out with a question left. True when the panel has it, and otherwise Claude is asked to ask it.
async function askAboutPatch($: EngineInterface, typed: string, reply: Reply): Promise<boolean> {
  const isFree = !ours && !(await isOpen($)) && (await openWindows($)).length === 0
  // a look's answer has the title only with its question
  if (isFree && (await start($, 'cad-release', typed, { ...reply, title: reply.title ?? reply.ask?.title }, 0))) return true
  const why = 'A release from /cad-release is out, and it has a question left that the panel can\'t take. Ask it by following this:'
  const text = await handOver($, (await hasBox($)) ? 'box' : 'print', why, { name: 'cad-release', typed, answers: {}, follow: reply.follow })
  submit($, text)
  return false
}

// A release that isn't on its way anymore: Claude hears how it stands, and a question that's left gets asked.
// `again` is what runs it again after a failed check. True when the panel has the question.
async function releaseOver($: EngineInterface, typed: string, reply: Reply, { again = typed, isHeard = false } = {}): Promise<boolean> {
  await ended($, again, reply, isHeard)
  return reply.follow ? askAboutPatch($, typed, reply) : false
}

// The looks are timed here, because release.tsx can't be handed a function that asks.
async function follow($: EngineInterface, typed: string, startedAt: number, reply: Reply): Promise<void> {
  const run = await followRelease($, typed, startedAt, reply)
  if (run) lookLater($, run)
}

// The next look comes five seconds after the last answer, so there are never two at once.
function lookLater($: EngineInterface, run: Following): void {
  run.looker = $.clock.after(5000, () => void lookAgain($, run))
}

async function lookAgain($: EngineInterface, run: Following): Promise<void> {
  const reply = await look($, run)
  if (!reply) return
  if (isOnItsWay(reply)) return lookLater($, run)
  await releaseOver($, run.typed, reply, { again: run.version })
}

async function noteOrigin($: EngineInterface, from: string): Promise<void> {
  if (isPerson(from)) isRemote = from === 'bridge'
  if (from === 'bridge') for (const id of await openWindows($)) await $.ui.close({ id })
}

const shown = (text: string) => ({ text, isTextDisplayOnly: true as const })

// A window gets no more than 100,000 characters, its other fields included.
const MOST = 99_000
const CUT = '… (cut, too long for this window)'

// What the window draws. When it's too much, the longest descriptions are cut to the same length.
const forBoard = (items: Item[], epics: Omit<Epic, 'type'>[]) => {
  const cutTo = (most: number) => {
    const cut = (text: string) => (text.length <= most ? text : text.slice(0, most) + CUT)
    return {
      items: items.map(({ id, title, type, epic, description, is_ready, is_started }) =>
        ({ id, title, type, epic, is_ready, is_started, description: cut(description) })),
      epics: epics.map(({ id, title, description }) => ({ id, title, type: 'epic' as const, description: cut(description) })),
    }
  }
  let most = Math.max(0, ...[...items, ...epics].map(row => row.description.length))
  let rows = cutTo(most)
  while (JSON.stringify(rows).length > MOST && most > 0) rows = cutTo((most = Math.floor(most * 0.9)))
  return rows
}

const hear = ($: EngineInterface, { items, epics = [] }: Reply, said: string, isRefused: boolean) =>
  update($, board, now => ({ ...now, ...(items ? forBoard(items, epics) : {}), count: now.count + 1, said, isRefused }))

const listed = ($: EngineInterface) => program($, 'cad-backlog', 'line', {})

// A refusal comes without the list, so that takes a second look.
const hearBack = async ($: EngineInterface, reply: Reply, said: string) =>
  hear($, reply.items ? reply : await listed($), said, !reply.ok)

// The window sends the line a person would type.
async function changeFromBoard($: EngineInterface, request: object): Promise<void> {
  const reply = await program($, 'cad-backlog', 'line', request)
  await hearBack($, reply, reply.ok ? reply.saved ?? '' : 'Not saved: ' + reply.detail)
}

// c starts what's selected. The window stays when it can't, and says why.
async function startFromBoard($: EngineInterface, typed: string): Promise<void> {
  const reply = await startItem($, typed)
  if (reply.needs === 'claude') return
  // the window has one row for it, and git can take several
  await hearBack($, reply, (reply.ok ? reply.saved : reply.detail) ?? '')
}

async function openBoard($: EngineInterface, reply: Reply, canStart: boolean): Promise<boolean> {
  await update($, board, now => ({ ...now, canStart }))
  await hear($, reply, '', false)
  return openWindow($, BOARD, 'Backlog')
}

// What closing the panel would throw away, in words, and '' when that's nothing.
async function atStake($: EngineInterface): Promise<string> {
  const all = await read($, asking)
  if (!all) return ''
  const text = (await read($, unsent)).trim()
  const answer = all.questions[await read($, current)]?.answer
  // Claude's own questions hand over what's answered, so there only what isn't saved gets lost.
  const isProgram = Boolean(ours || all.unsaved)
  const lost = [
    all.drafted && 'the drafted text',
    isProgram && all.questions.some(q => q.status === 'done') && 'your answers',
    all.questions.some(q => q.several && q.status === 'open' && q.picks.length > 0) && 'your ticks',
    text !== '' && text !== answer && 'what you typed',
  ].filter(Boolean)
  return lost.length < 2 ? String(lost[0] ?? '') : lost.slice(0, -1).join(', ') + ' and ' + lost.at(-1)
}

// Escape and the ✕ both ask here first. False when there's nothing to lose.
async function askFirst($: EngineInterface): Promise<boolean> {
  const lost = await atStake($)
  const all = await read($, asking)
  if (!lost || !all) return false
  await update($, leaving, () => lost)
  // this gives the panel the keyboard again, which the ✕ and the chat had taken
  await reopen($, all)
  return true
}

async function dismiss($: EngineInterface): Promise<void> {
  await update($, leaving, () => '')
  const run = ours
  ours = null
  await $.ui.close({ id: PANE })
  if (run) $.ui.log(dropped(run))
}

// y closes it and any other key keeps it open, wherever the keyboard is.
async function answerLeaving($: EngineInterface, key: string): Promise<void> {
  if (key === 'y') await dismiss($)
  else await update($, leaving, () => '')
}

async function talk($: EngineInterface, run: Run, q: Question): Promise<void> {
  run.talk = [
    'They want to talk about this one:',
    q.ask, ...q.choices.map(choice => '- ' + choice + (q.recommended.includes(choice) ? ' (recommended)' : '')), details(q),
  ].join('\n')
  await $.prompt.fill({ text: 'About "' + q.ask + '" ' })
}

export const register: Register = on => {
  on('session.start', async ($, e, next) => {
    // A claude -p run is offered every registered tool, and nobody there could answer this one.
    if (e.isInteractive) {
      await $.tool.register({
        name: RELEASE,
        title: 'Run the release again',
        description:
          'Only after a failed check of /cad-release, once its fix is committed and the user is back on their branch: runs the release again with the same version and shows it in the panel. It refuses at any other time.',
        inputSchema: { type: 'object', properties: {} },
      })
      await $.tool.register({
        name: 'ask',
        title: 'Ask in the panel',
        description:
          'Asks the user one or more questions in a side panel and waits for the answers. Use it for a decision the user has to make. Give each question as a plain sentence with two to four choices, the one you recommend first, and don\'t mark it yourself. Say why you recommend it in reasons and what it costs in downside, both in short Markdown. Set several when more than one of up to ten choices may be picked. Only then may you leave the recommendation out, or name the choices it covers in recommended. Leave choices out for an answer the user types, and set required when it can\'t be empty.',
        inputSchema: {
          type: 'object',
          required: ['title', 'questions'],
          properties: {
            title: { type: 'string' },
            unsaved: { type: 'string', description: 'Only from the program: what closing leaves unsaved' },
            drafted: { type: 'boolean', description: 'Only from the program: the questions hold drafted text' },
            seal: { type: 'string', description: 'Only from the program: pass it on as it came' },
            questions: {
              type: 'array', minItems: 1,
              items: {
                type: 'object',
                required: ['name', 'ask'],
                properties: {
                  name: { type: 'string', description: 'Two to four words for the list of questions' },
                  title: { type: 'string', description: 'What the list shows in place of the name' },
                  ask: { type: 'string' },
                  choices: { type: 'array', minItems: 2, maxItems: 10, items: { type: 'string' } },
                  reasons: { type: 'string' },
                  downside: { type: 'string' },
                  several: { type: 'boolean', description: 'More than one choice may be picked' },
                  none: { type: 'string', description: 'With several, the choice that means none of the others' },
                  recommended: { type: 'array', items: { type: 'string' }, description: 'With several, the choices you recommend' },
                  required: { type: 'boolean', description: 'Without choices, the answer can\'t be left empty' },
                },
              },
            },
          },
        },
      })
    }
    // last, so a failure here can't cost the tools. After a reload a release's old line is still there.
    $.ui.status(undefined)
    await inheritedCopy($)
    await lookForAgents($)
    return next(e)
  })

  // Claude's own calls of the program: the session's fill goes in, and a safe point comes out.
  on('tool.call', { tool: 'Bash', command: NEXT_CALL }, async ($, e, next) => {
    if (e.agentId) return next(e)
    await passOnFill($)
    const ran = await next(e)
    const reply = replyOf(ran)
    if (reply) take(reply)
    return ran
  })

  // Claude Code skips a hook that breaks and runs the command as it was. What Claude saves for you would end up in an
  // agent's copy then, and be gone with the next one, so the catch refuses it.
  on('tool.call', { tool: 'Bash', command: /cadence-database/ }, async ($, e, next) =>
    next({ ...e, command: await offTheCopy($, e.command, e.agentId) }),
  ).catch(($, e, next) =>
    next.called ? next(e) : { deny: "Cadence couldn't find out whose database this command is for, so it didn't run: " + whyBroken(next.error) },
  )

  // Before `ask`'s hook, and it does what typing the command does. You said yes to the fix already.
  on('tool.call', { tool: RELEASE_TOOL }, async $ => {
    const typed = toRunAgain()
    if (typed === null) return { deny: 'There\'s no failed check to run again. /cad-release is for the user to type.' }
    const startedAt = await $.clock.now()
    const reply = await program($, 'cad-release', 'line', { typed })
    tell($, reply.saved ?? '')
    if (isOnItsWay(reply)) await follow($, typed, startedAt, reply)
    else await releaseOver($, typed, reply, { isHeard: true })
    const failed = reply.failed && 'failed: ' + JSON.stringify(reply.failed)
    return { result: reply.ok ? [reply.saved, reply.text, failed].filter(Boolean).join('\n\n') : whyFailed(reply) }
  })

  // Answered here and not at tool.run, so nobody is asked for permission to be asked a question.
  on('tool.call', { tool: TOOL }, async ($, e) => {
    if (ours) return { result: notOpened('It is open with the questions of /' + ours.name + '.') }
    const [window] = await openWindows($)
    if (window) return { result: notOpened(WINDOWS[window]) }
    if (await isOpen($)) return { deny: 'The panel is open with something else. Wait until it is closed, then ask again.' }
    const input = e as unknown as { tool_use_id: string; title: string; questions: Asked[]; unsaved?: string; drafted?: boolean; seal?: string }
    const bad = input.questions.find(problem)
    if (bad) return { deny: '"' + bad.ask + '" ' + problem(bad) + '. Fix it and ask again.' }
    // Claude fills these in for its own questions too, so they only count with the program's seal.
    const fromProgram = input.seal === sealOf(input.questions) ? { unsaved: input.unsaved, drafted: input.drafted } : {}
    const all: Asking = { ...unanswered(input.title, input.questions), ...fromProgram }
    if (isRemote) return { result: 'The user is on their phone and has not seen the questions. Ask them ' + BOX }
    await update($, asking, () => all)
    latest = all
    isInText = true
    await show($, 0)
    // Waiting on a pane that was never drawn would hang, so open it first and wait second.
    const opened = await $.ui.open(pane(all))
    if (!opened.isPlaced) {
      await $.ui.close({ id: PANE })
      return { result: notOpened(opened.reason) }
    }
    await remember($, input.tool_use_id, all.questions)
    let closed: UiOpenResult
    // A message from your phone can arrive while the panel opens, and a close from back then is lost.
    if (isRemote) {
      await $.ui.close({ id: PANE })
      closed = { isPlaced: true, value: 'phone' }
    } else {
      closed = await $.ui.open({ ...pane(all), wait: true })
    }
    const lines = latest.questions.map(q => '- ' + q.ask + '\n  ' + (q.status === 'done' ? 'Answer: ' + (q.answer || 'left empty') : 'Not answered.'))
    const talk = closed.isPlaced && typeof closed.value === 'number' ? all.questions[closed.value] : undefined
    // The program's questions closed any other way than these end the run, and no answer goes over.
    if (all.unsaved && !talk && !(closed.isPlaced && (closed.value === 'done' || closed.value === 'phone')))
      return { result: CLOSED_UNSAVED }
    const ending = closed.isPlaced && closed.value === 'phone'
      ? 'The user sent a message from their phone, so the panel closed. Read the message first, then ask what is not answered ' + BOX
      : talk
        ? 'The user closed the panel to talk about this one first: "' + talk.ask + '" Discuss it in the chat, then ask again.'
        : latest.questions.some(q => q.status === 'open')
          ? 'The user closed the panel early. Bring up what is not answered in the chat.'
          : 'Every question is answered.'
    // after you stopped Claude the answers go nowhere, so the chat keeps them as not answered
    if (!(closed.isPlaced && closed.origin?.kind === 'unload')) await remember($, input.tool_use_id, latest.questions)
    return { result: ['The user answered in the panel:', ...lines, ending].join('\n') }
  })

  on('ui.toast', (_, e, next) => (next.origin.plugin === HEADROOM ? { value: undefined } : next(e)))

  // Before the loop, or a command from Headroom would reach the program first.
  on('command.run', { origin: { kind: 'plugin', name: HEADROOM } }, () => ({}))

  // The program gets every typed line first, and Claude hears only of the ones it has to go on with.
  for (const [command, name] of Object.entries(PROGRAMS)) {
    on('command.run', { command }, async ($, e, next) => {
      const from = e.origin.kind
      await noteOrigin($, from)
      // what you run yourself is always checked in full
      if (isPerson(from)) await markAfterClear($, false)
      const isRelease = name === 'cad-release'
      // a phone and a headless run have no panel to follow a release in, so Claude makes the calls there
      if (isRelease && from !== 'composer') return next(e)
      const onItsWay = isRelease ? await showRelease($) : null
      if (onItsWay !== null) return shown(onItsWay)
      // the panel counts from when you ran it
      const startedAt = isRelease ? await $.clock.now() : 0
      const isBusy = from === 'composer' && (await isOpen($))
      const reply = await program($, name, 'line', { typed: e.args, ...(isBusy ? { isBusy } : {}) })
      if (isRelease && isOnItsWay(reply)) {
        tell($, reply.saved ?? '')
        await follow($, e.args, startedAt, reply)
        return shown(reply.text ?? '')
      }
      // out, with a question left. It comes before the check for a busy panel, which says nothing was saved.
      if (isRelease && reply.follow) {
        const isAsked = await releaseOver($, e.args, reply)
        return shown([reply.saved, isAsked && 'The questions are in the panel.'].filter(Boolean).join('\n'))
      }
      // Claude doesn't see what's shown, so it has to be told how it ended
      if (isRelease && !reply.needs) await releaseOver($, e.args, reply)
      if (!reply.ok) return shown(whyFailed(reply))
      // Only the list itself comes with both a text and its items. /cad-next has a window for epics alone too.
      const canStart = name === 'cad-next'
      const rows = (reply.items?.length ?? 0) + (canStart ? reply.epics?.length ?? 0 : 0)
      if (from === 'composer' && reply.text && rows > 0 && e.presentation.isFullscreen) {
        if (isBusy) return shown(BUSY)
        if (await openBoard($, reply, canStart)) return shown(WINDOWS[BOARD])
      }
      if (reply.settings && !reply.needs) await showChanged($, reply.settings)
      if (!reply.needs) return shown([reply.saved, reply.text].filter(Boolean).join('\n'))
      if (isBusy) return shown(BUSY)
      if (from === 'composer' && reply.settings && (await openSettings($, reply.settings))) return shown(WINDOWS[SETTINGS])
      if (reply.needs === 'claude') {
        tellFirstLines($, reply)
        return next(e)
      }
      // the settings have their own panel, so without it their questions go to the question box
      if (from === 'composer' && !reply.settings && (await start($, name, e.args, reply, startedAt))) return shown('The questions are in the panel.')
      // From the phone the message goes on even without a question box, because prompt.submit closes the panel.
      if (from === 'bridge' || (await hasBox($))) return next(e)
      const printed = await program($, name, 'print', { typed: e.args })
      if (!printed.ok) return shown(whyFailed(printed))
      return {
        text: printed.text,
        context: [await handOver($, 'print', 'The user ran /' + name + ', and code printed its questions. When their next message answers them, follow this:', { name, typed: e.args, answers: {} })],
      }
    })
  }

  on('ui.close', { id: PANE }, async ($, e, next) => {
    if (e.origin.kind !== 'person') return next(e)
    if (ours?.isRunning) return { value: undefined }
    // answering without next keeps the panel open
    if (await askFirst($)) return { value: undefined }
    if (!ours) return next(e)
    const run = ours
    ours = null
    const closed = await next(e)
    $.ui.log(dropped(run))
    return closed
  })

  // Not at prompt.submit: that waits for the open panel to close, because a message is queued while a tool runs.
  on('session.receive', { origin: { kind: 'bridge' } }, async ($, e, next) => {
    // The message goes in first, so Claude has it by the time the panel hands back.
    const received = await next(e)
    await noteOrigin($, e.origin.kind)
    if (!ours && (await isOpen($))) await $.ui.close({ id: PANE, value: 'phone' })
    return received
  })

  on('prompt.submit', async ($, e, next) => {
    hearMessage(e)
    const from = e.origin.kind
    await noteOrigin($, from)
    // a command is answered in code, so the news waits for something Claude reads
    const isYours = isPerson(from) && !e.command
    const ended = isYours ? takeNews() : ''
    const news = ended && 'This is how /cad-release ended. The user has seen it:\n' + ended
    const noted = (note: string) => {
      const notes = [news, note].filter(Boolean)
      return notes.length === 0 ? e : { ...e, context: [...(e.context ?? []), ...notes] }
    }
    if (ours) {
      const run = ours
      let note = ''
      if (from === 'bridge' && !run.isRunning) {
        ours = null
        const why = 'The panel of /' + run.name + ' closed, because the user sent this message from their phone. Read the message first, then carry on with this:'
        note = await handOver($, (await hasBox($)) ? 'box' : 'print', why, { ...run, answers: withFinished(run) })
        await $.ui.close({ id: PANE })
      } else if (from === 'composer') {
        note = e.command || run.talk === '' ? inPanel(run) : inPanel(run) + '\n\n' + run.talk
        if (!e.command) run.talk = ''
      }
      return next(noted(note))
    }
    // In code mode Claude has to search for the tool, and sometimes it doesn't bother, so it's told.
    const isOurCommand = (from === 'composer' || from === 'plugin') && e.command?.name.startsWith('cadence:')
    return next(noted(isOurCommand ? 'This session has the tool ' + TOOL + '.' : ''))
  })

  // Claude Code skips a hook that breaks and starts the agent anyway. It would run the command for its order itself and
  // then work on your own database, so the catch refuses it.
  on('agent.spawn', ($, e, next) => startWithOrder($, e, next)).catch(($, e, next) => refuseWhenBroken($, e, next))

  on('turn.start', async ($, e, next) => {
    if (e.agentId) await hearStart($, e.agentId, e.text)
    return next(e)
  })

  on('turn.step', async function* ($, e, next) {
    // a session that was compacted or rewound can be past 33% again by the end of the turn
    if (!e.agentId) await pastFirst($)
    const answered = yield* next(e)
    if (e.agentId) await hearAnswer($, e.agentId, answered.usage)
    return answered
  })

  on('turn.complete', async ($, e, next) => {
    if (!e.agentId) {
      // first, because turnEnded forgets that a clear is due and sets the timer for it
      await remind($, e.reason)
      turnEnded($, e.reason)
    } else hearEnd(e.agentId)
    return next(e)
  })

  on('ui.focus', { requestId: PANE }, async (_, e, next) => {
    const moved = await next(e)
    if (!moved.deny) {
      isInText = e.element?.startsWith('text-') ?? false
      held = e.element ?? held
    }
    return moved
  })

  // Left would leave the conversation for the session list, so the panel keeps every key it has no use for.
  on('ui.key', { requestId: PANE }, async ($, e, next) => {
    if (ours?.isRunning && e.key === 'escape') return {}
    // while it asks, every key is the answer, so the text box keeps what's in it
    if ((await read($, leaving)) && !e.ctrl && !e.meta) {
      await answerLeaving($, e.key)
      return {}
    }
    if (e.key === 'escape') {
      if (!(await askFirst($))) await dismiss($)
      return {}
    }
    const isTyping = await read($, typing)
    if (e.ctrl || e.meta || (isTyping && isInText)) return next(e)
    const index = await read($, current)
    const questions = (await read($, asking))?.questions ?? []
    const question = questions[index]
    if (e.key === 'left') {
      if (index > 0) await go($, index - 1)
      return {}
    }
    if (e.key === 'right') {
      if (index < questions.length - 1) await go($, index + 1)
      return {}
    }
    const letters = isTyping ? '' : LETTERS.slice(0, (question?.choices.length ?? 0) + (question?.several ? 0 : 1))
    return e.key.length === 1 && !letters.includes(e.key) ? {} : next(e)
  })

  // With text in the chat box the panel can't take the keyboard, so the answer is heard there too.
  // First, so an Escape is an answer before it's the one below.
  on('ui.key', { component: 'Prompt' }, async ($, e, next) => {
    if (e.ctrl || e.meta || !(await read($, leaving)) || !(await isOpen($))) return next(e)
    // a key that isn't answered in 50 ms goes on into the message, so don't wait here
    void answerLeaving($, e.key)
    return {}
  })

  on('ui.key', { component: 'Prompt', key: 'right' }, async ($, e, next) => {
    const all = await read($, asking)
    if (!all || !(await isOpen($)) || (await $.prompt.read()).text !== '') return next(e)
    await reopen($, all)
    return {}
  })

  // While Claude waits for the panel, this Escape would stop it and take the panel along.
  on('ui.key', { component: 'Prompt', key: 'escape' }, async ($, e, next) =>
    !ours && (await isOpen($)) && (await askFirst($)) ? {} : next(e),
  )

  on('ui.message', { element: BOARD }, async ($, e) => {
    // The hook has ten seconds, and the program can take longer.
    const { start } = e.data as { start?: string }
    void (start ? startFromBoard($, start) : changeFromBoard($, e.data as object))
    return {}
  })

  on('ui.message', { element: 'keys' }, ($, e) => {
    hearKeys($, e.data)
    return {}
  })

  // In the full window no key gets here while the field has the keyboard, but up and down move the keyboard.
  on('ui.focus', { requestId: SETTINGS }, async ($, e, next) => {
    const moved = await next(e)
    if (!moved.deny && e.origin.kind === 'person' && e.element !== 'value') await leaveText($)
    return moved
  })

  // This never comes in the full window, so no key counts twice.
  on('ui.key', { requestId: SETTINGS }, ($, e, next) => (takeKey($, e) ? {} : next(e)))

  on('ui.render', { component: 'Pane', requestId: SETTINGS }, ($, e) => drawSettings($, e))

  on('ui.render', { component: 'Pane', requestId: RELEASE }, ($, e) => drawRelease($, e))

  on('ui.render', { component: 'AbovePrompt' }, ($, e, next) => drawAgents($, e, next))

  on('ui.render', { component: 'ToolUse', props: { tool: TOOL } }, ($, e, next) => drawCall($, e, next))

  on('ui.render', { component: 'ToolResult', props: { tool: TOOL } }, ($, e, next) => drawResult($, e, next))

  // The window draws a list of its own, so the wheel reaches it as a count.
  on('ui.scroll', { requestId: BOARD }, async ($, e, next) => {
    if (e.origin.kind !== 'person') return next(e)
    await update($, wheel, count => count + e.by)
    return {}
  })

  on('ui.render', { component: 'Pane', requestId: BOARD }, async ($, e) => {
    if (e.surface !== 'terminal' || e.props.placement !== 'full') {
      isAway = true
      const { Text } = $.ui.resolve(e)
      return <Text>Click here to go back to the backlog. Escape closes it.</Text>
    }
    const { Client } = $.ui.resolve(e)
    if (isAway) {
      isAway = false
      void listed($).then(reply => hear($, reply, '', false))
    }
    const props = { ...(await read($, board)), wheel: await read($, wheel) }
    return <Client key={BOARD} module="./board.tsx" props={props} width={e.props.bodyColumns} height={e.props.scroll.bodyRows} autoFocus />
  })

  on('ui.render', { component: 'Pane', requestId: PANE }, async ($, e) => {
    const { Box, Text, Button, Input, Markdown } = $.ui.resolve(e)
    const all = await read($, asking)
    const index = await read($, current)
    const isTyping = await read($, typing)
    const isSaved = await read($, saved)
    const isMissing = await read($, missing)
    const lost = await read($, leaving)
    const question = all?.questions[index]
    if (!all || !question) return <Text dimColor>Loading the questions…</Text>

    const total = all.questions.length
    const isAnswered = question.several ? question.picks.length > 0 : question.status === 'done'
    const isLast = isAnswered && all.questions.every((q, i) => i === index || q.status === 'done')
    const isShort = e.props.scroll.bodyRows < tallest(all, e.props.bodyColumns)
    const gap = isShort ? 0 : 1
    const isTitled = all.questions.some(q => q.title)
    // A title can be long, so it's cut to leave room for the mark and a short answer.
    const listed = (q: Question) => shorten(q.title ?? q.name, e.props.bodyColumns - 12)
    const widest = Math.max(...all.questions.map(q => listed(q).length))
    const isTyped = question.choices.length === 0
    const isOwn = question.status === 'done' && !question.choices.includes(question.answer)
    // The answers stay put below the story only while that leaves it some rows. The 3 are the title, "Something else" and the keys.
    const pinned = question.choices.length + 3 + height(BUTTONS, e.props.bodyColumns) + (isTitled ? total : 0)
    const isRoomy = !isShort || e.props.scroll.bodyRows - pinned >= 6

    const option = (key: string, hotkey: string | undefined, isPicked: boolean, text: string, note: string, onPress: () => Promise<void>) => (
      <Button key={key} hotkey={hotkey} plain label={text} {...(key === 'choice-0' ? { autoFocus: true as const } : {})} onPress={onPress}>
        <Text bold={isPicked} color={isPicked ? 'success' : undefined}>
          {question.several ? (isPicked ? '■ ' : '□ ') : isPicked ? '● ' : '○ '}
          {text}
        </Text>
        {note !== '' && <Text dimColor>{'  (' + note + ')'}</Text>}
      </Button>
    )

    const steps = (
      <Box flexDirection="column">
        {all.questions.map((q, i) => {
          const isHere = i === index
          const isDone = q.status === 'done'
          return (
            <Text wrap="truncate-end">
              <Text color={isDone ? 'success' : isHere ? 'suggestion' : undefined}>{isDone ? '✓' : isHere ? '▶' : '·'} </Text>
              <Text bold={isHere} color={isHere ? 'suggestion' : undefined} dimColor={!isHere && !isDone}>
                {listed(q).padEnd(widest + 2)}
              </Text>
              <Text dimColor>{shorten(q.answer, e.props.bodyColumns - widest - 6)}</Text>
            </Text>
          )
        })}
      </Box>
    )

    const answering = (
      <Box flexDirection="column" rowGap={gap}>
        {!isTyping && (
          <Box flexDirection="column" rowGap={gap}>
            {question.choices.map((choice, i) =>
              option(
                'choice-' + i, LETTERS[i],
                question.several ? question.picks.includes(choice) : question.status === 'done' && question.answer === choice,
                choice, question.recommended.includes(choice) ? 'recommended' : '',
                () => (question.several ? tick($, index, choice) : save($, index, choice)),
              ),
            )}
            {!question.several && option('own', LETTERS[question.choices.length], isOwn, isOwn ? inWords(question) : 'Something else', isOwn && question.answer !== '' ? 'your words' : '', () => type($, index))}
          </Box>
        )}

        {isTyping && (
          <Box flexDirection="column" rowGap={gap}>
            <Input
              key={'text-' + index}
              label="Your answer"
              placeholder="Say it in your own words"
              value={isOwn ? question.answer : undefined}
              submitLabel="save"
              autoFocus
              onInput={text => update($, unsent, () => text)}
              onSubmit={text => save($, index, text)}
            />
            {isMissing && <Text color="error">✗ Not saved: this one needs an answer</Text>}
            {(!isTyped || isOwn) && <Button key="cancel" label="Never mind" onPress={() => go($, index)} />}
          </Box>
        )}

        {(!isTyping || isTyped) && (
          <Box flexDirection="row" flexWrap="wrap" columnGap={2}>
            {index > 0 && <Button key="back" label="Back" onPress={() => go($, index - 1)} />}
            {!isTyping && (
              <Button
                key="next"
                label={isLast ? 'Done' : 'Next'}
                onPress={async () => {
                  if (question.several && isAnswered) await change($, index, { status: 'done', answer: question.picks.join('; ') })
                  if (isLast && ours) return void round($, ours)
                  if (isLast) return $.ui.close({ id: PANE, value: 'done' })
                  const after = all.questions.findIndex((q, i) => i > index && q.status === 'open')
                  return go($, after >= 0 ? after : isAnswered ? all.questions.findIndex((q, i) => i !== index && q.status === 'open') : (index + 1) % total)
                }}
              />
            )}
            <Button key="talk" label="Talk to Claude about it" onPress={() => (ours ? talk($, ours, question) : $.ui.close({ id: PANE, value: index }))} />
            {isSaved && <Text color="success">✓ Answered</Text>}
          </Box>
        )}

        {(!isShort || isTitled) && total > 1 && steps}
        {lost === '' && (e.props.isFocused ? (
          <Text dimColor>↑↓ {isTyping ? 'move' : 'move or scroll   Tab next answer'}   Enter {isTyping ? 'save' : question.several ? 'tick' : 'choose'}   {total > 1 && !isTyping ? '← → other questions   ' : ''}Esc close</Text>
        ) : (
          <Text color="warning">You're typing in the chat. Press → in an empty prompt to come back here.</Text>
        ))}
      </Box>
    )

    return (
      <Box flexDirection="column" rowGap={gap}>
        <Text>
          <Text bold>{all.title}</Text>
          <Text dimColor>{total === 1 ? '' : '  Question ' + String(index + 1) + ' of ' + String(total)}</Text>
        </Text>

        {!isRoomy && question.title && <Text bold wrap="truncate-end">{question.title}</Text>}

        {/* Only this part scrolls, so a long story can't push the title or the closing question out of view. */}
        <Box flexDirection="column" rowGap={gap} overflowY="scroll">
          {all.trouble && <Text color="error">✗ {all.trouble}</Text>}
          {all.note && <Text dimColor>{all.note}</Text>}

          <Text bold color="suggestion">{question.ask}</Text>
          {details(question) !== '' && <Markdown text={details(question)} />}
          {!isRoomy && answering}
        </Box>

        {isRoomy && answering}
        {lost !== '' && <Text color="warning">Close and lose {lost}? y closes it, any other key keeps it open.</Text>}
      </Box>
    )
  })
}
