import { atom, read, update } from 'claude-code'
import type { EngineInterface, Register } from 'claude-code'

import type { Asking, Question } from '../types'

const PANE = 'ask'
const TOOL = 'mcp__cadence__ask'
const LETTERS = 'abcde'

const asking = atom({ plugin: 'cadence', key: 'asking' } as const, null)
const current = atom({ plugin: 'cadence', key: 'current' } as const, 0)
const typing = atom({ plugin: 'cadence', key: 'typing' } as const, false)
const saved = atom({ plugin: 'cadence', key: 'saved' } as const, false)

// The waiting call reads its answers here: its own $.state reads stay as they were when it started.
let latest: Asking | null = null

const shorten = (text: string, room: number) => (text.length <= room ? text : text.slice(0, Math.max(0, room - 1)) + '…')

const details = (q: Question) => q.reasons + '\n\n**Downside:** ' + q.downside

// Words wrap before the edge, so this counts on three quarters of each line.
const height = (text: string, columns: number) =>
  text.split('\n').reduce((sum, line) => sum + Math.max(1, Math.ceil(line.length / (columns * 0.75))), 0)

// The rows the tallest question takes, with a blank line after each part.
const tallest = (all: Asking, columns: number) =>
  Math.max(...all.questions.map(q =>
    [all.title, q.ask, details(q), ...q.choices, 'Something else', 'buttons', 'keys']
      .reduce((sum, part) => sum + height(part, columns) + 1, all.questions.length)))

// Every open sets all of this again, so coming back from the prompt has to pass the same.
const pane = (all: Asking) => ({ id: PANE, title: all.title, focus: true, closeOnEscape: true, rows: tallest(all, 80) } as const)

async function isOpen($: EngineInterface): Promise<boolean> {
  return (await $.ui.panes()).some(open => open.id === PANE)
}

async function focus($: EngineInterface, key: string): Promise<void> {
  await $.ui.focus({ requestId: PANE, key })
}

async function change($: EngineInterface, index: number, next: Partial<Question>): Promise<void> {
  await update($, asking, all => all && { ...all, questions: all.questions.map((q, i) => (i === index ? { ...q, ...next } : q)) })
  latest = await read($, asking)
}

async function save($: EngineInterface, index: number, text: string): Promise<void> {
  if (text.trim() === '') return
  await change($, index, { status: 'done', answer: text.trim() })
  await update($, typing, () => false)
  await update($, saved, () => true)
  await focus($, 'next')
}

async function show($: EngineInterface, index: number): Promise<void> {
  await update($, typing, () => false)
  await update($, saved, () => false)
  await update($, current, () => index)
}

async function go($: EngineInterface, index: number): Promise<void> {
  await show($, index)
  await focus($, 'choice-0')
}

async function type($: EngineInterface): Promise<void> {
  await update($, saved, () => false)
  await update($, typing, () => true)
  await focus($, 'text')
}

export const register: Register = on => {
  on('session.start', async ($, e, next) => {
    // A claude -p run is offered every registered tool, and nobody there could answer this one.
    if (e.isInteractive) {
      await $.tool.register({
        name: 'ask',
        title: 'Ask in the panel',
        description:
          'Asks the user one or more questions in a side panel and waits for the answers. Use it for a decision the user has to make. Give each question as a plain sentence with two to four choices, the one you recommend first, and don\'t mark it yourself. Say why you recommend it in reasons and what it costs in downside, both in short Markdown.',
        inputSchema: {
          type: 'object',
          required: ['title', 'questions'],
          properties: {
            title: { type: 'string' },
            questions: {
              type: 'array', minItems: 1, maxItems: 8,
              items: {
                type: 'object',
                required: ['name', 'ask', 'choices', 'reasons', 'downside'],
                properties: {
                  name: { type: 'string', description: 'Two to four words for the list of questions' },
                  ask: { type: 'string' },
                  choices: { type: 'array', minItems: 2, maxItems: 4, items: { type: 'string' } },
                  reasons: { type: 'string' },
                  downside: { type: 'string' },
                },
              },
            },
          },
        },
      })
    }
    return next(e)
  })

  // Answered here and not at tool.run, so nobody is asked for permission to be asked a question.
  on('tool.call', { tool: TOOL }, async ($, e) => {
    if (await isOpen($)) return { deny: 'The panel is open with something else. Wait until it is closed, then ask again.' }
    const input = e as unknown as { title: string; questions: Omit<Question, 'status' | 'answer'>[] }
    const all: Asking = { title: input.title, questions: input.questions.map(q => ({ ...q, status: 'open', answer: '' })) }
    await update($, asking, () => all)
    latest = all
    await show($, 0)
    // Waiting on a pane that was never drawn would hang, so open it first and wait second.
    const opened = await $.ui.open(pane(all))
    if (!opened.isPlaced) {
      await $.ui.close({ id: PANE })
      return { result: 'The panel could not open here: ' + opened.reason + ' The user has not seen the questions.' }
    }
    const closed = await $.ui.open({ ...pane(all), wait: true })
    const lines = latest.questions.map(q => '- ' + q.ask + '\n  ' + (q.status === 'done' ? 'Answer: ' + q.answer : 'Not answered.'))
    const talk = closed.isPlaced && typeof closed.value === 'number' ? all.questions[closed.value] : undefined
    const ending = talk
      ? 'The user closed the panel to talk about this one first: "' + talk.ask + '" Discuss it in the chat, then ask again.'
      : latest.questions.some(q => q.status === 'open')
        ? 'The user closed the panel early. Bring up what is not answered in the chat.'
        : 'Every question is answered.'
    return { result: ['The user answered in the panel:', ...lines, ending].join('\n') }
  })

  // Left would leave the conversation for the session list, so the panel keeps every key it has no use for.
  on('ui.key', { requestId: PANE }, async ($, e, next) => {
    if (e.ctrl || e.meta || (await read($, typing))) return next(e)
    const index = await read($, current)
    const questions = (await read($, asking))?.questions ?? []
    if (e.key === 'left') {
      if (index > 0) await go($, index - 1)
      return {}
    }
    if (e.key === 'right') {
      if (index < questions.length - 1) await go($, index + 1)
      return {}
    }
    const letters = LETTERS.slice(0, (questions[index]?.choices.length ?? 0) + 1)
    return e.key.length === 1 && !letters.includes(e.key) ? {} : next(e)
  })

  on('ui.key', { component: 'Prompt', key: 'right' }, async ($, e, next) => {
    const all = await read($, asking)
    if (!all || !(await isOpen($)) || (await $.prompt.read()).text !== '') return next(e)
    await $.ui.open(pane(all))
    return {}
  })

  on('ui.render', { component: 'Pane', requestId: PANE }, async ($, e) => {
    const { Box, Text, Button, Input, Markdown } = $.ui.resolve(e)
    const all = await read($, asking)
    const index = await read($, current)
    const isTyping = await read($, typing)
    const isSaved = await read($, saved)
    const question = all?.questions[index]
    if (!all || !question) return <Text dimColor>Loading the questions…</Text>

    const total = all.questions.length
    const settled = all.questions.filter(q => q.status === 'done').length
    const isShort = e.props.scroll.bodyRows < tallest(all, e.props.bodyColumns)
    const gap = isShort ? 0 : 1
    const widest = Math.max(...all.questions.map(q => q.name.length))
    const isOwn = question.status === 'done' && !question.choices.includes(question.answer)

    const option = (key: string, hotkey: string | undefined, isPicked: boolean, text: string, note: string, onPress: () => Promise<void>) => (
      <Button key={key} hotkey={hotkey} plain label={text} {...(key === 'choice-0' ? { autoFocus: true as const } : {})} onPress={onPress}>
        <Text bold={isPicked} color={isPicked ? 'success' : undefined}>
          {isPicked ? '● ' : '○ '}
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
            <Text>
              <Text color={isDone ? 'success' : isHere ? 'suggestion' : undefined}>{isDone ? '✓' : isHere ? '▶' : '·'} </Text>
              <Text bold={isHere} color={isHere ? 'suggestion' : undefined} dimColor={!isHere && !isDone}>
                {q.name.padEnd(widest + 2)}
              </Text>
              <Text dimColor>{shorten(q.answer, e.props.bodyColumns - widest - 6)}</Text>
            </Text>
          )
        })}
      </Box>
    )

    return (
      <Box flexDirection="column" rowGap={gap}>
        <Text>
          <Text bold>{all.title}</Text>
          <Text dimColor>{total === 1 ? '' : '  Question ' + String(index + 1) + ' of ' + String(total)}</Text>
        </Text>

        <Text bold color="suggestion">{question.ask}</Text>
        <Markdown text={details(question)} />

        {!isTyping && (
          <Box flexDirection="column" rowGap={gap}>
            {question.choices.map((choice, i) =>
              option('choice-' + i, LETTERS[i], question.status === 'done' && question.answer === choice, choice, i === 0 ? 'recommended' : '', () => save($, index, choice)),
            )}
            {option('own', LETTERS[question.choices.length], isOwn, isOwn ? question.answer : 'Something else', isOwn ? 'your words' : '', () => type($))}
          </Box>
        )}

        {isTyping && (
          <Box flexDirection="column" rowGap={gap}>
            <Input
              key="text"
              label="What should happen?"
              placeholder="Say it in your own words"
              submitLabel="save"
              autoFocus
              onSubmit={text => save($, index, text)}
            />
            <Button key="cancel" label="Never mind" onPress={() => go($, index)} />
          </Box>
        )}

        {!isTyping && (
          <Box flexDirection="row" columnGap={2}>
            {index > 0 && <Button key="back" label="Back" onPress={() => go($, index - 1)} />}
            <Button
              key="next"
              label={settled < total ? 'Next' : 'Done'}
              onPress={async () => {
                if (settled === total) return $.ui.close({ id: PANE })
                const after = all.questions.findIndex((q, i) => i > index && q.status === 'open')
                return go($, after >= 0 ? after : question.status === 'open' ? (index + 1) % total : all.questions.findIndex(q => q.status === 'open'))
              }}
            />
            <Button key="talk" label="Talk to Claude about it" onPress={() => $.ui.close({ id: PANE, value: index })} />
            {isSaved && <Text color="success">✓ Saved</Text>}
          </Box>
        )}

        {!isShort && total > 1 && steps}
        {e.props.isFocused ? (
          <Text dimColor>↑↓ move   Enter choose   {total > 1 ? '← → other questions   ' : ''}Esc close</Text>
        ) : (
          <Text color="warning">You're typing in the chat. Press → in an empty prompt to come back here.</Text>
        )}
      </Box>
    )
  })
}
