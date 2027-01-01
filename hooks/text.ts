// A user's text on one row, so its line breaks and tabs become spaces.
export const oneLine = (text: string) => text.replace(/\s+/g, ' ')

export const shorten = (text: string, room: number) => (text.length <= room ? text : text.slice(0, Math.max(0, room - 1)) + '…')

// The lines a text takes, broken at spaces, and inside a word only when it's longer than a line.
const wrap = (text: string, columns: number) =>
  text.split('\n').flatMap(line => {
    const lines: string[] = []
    let rest = line
    while (rest.length > columns) {
      const space = rest.lastIndexOf(' ', columns)
      const at = rest.slice(0, space + 1).trim() === '' ? columns : space
      lines.push(rest.slice(0, at))
      rest = rest.slice(at).trimStart()
    }
    return [...lines, rest]
  })

export const height = (text: string, columns: number) => wrap(text, columns).length

// A text on these rows, with … at the end when it needs more.
export const fit = (text: string, columns: number, rows: number) => {
  const lines = wrap(text, columns)
  return lines.length <= rows ? lines.join('\n') : [...lines.slice(0, Math.max(0, rows - 1)), (lines[rows - 1] ?? '').slice(0, columns - 1) + '…'].join('\n')
}
