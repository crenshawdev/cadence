// @ts-check
// agile-review.mjs - what a sprint's review shows (D-16): the sprint's "done when" lines as its file holds them, and each story with what it delivers, its acceptance lines with
// what each check showed, and its held and no-commit marks; it writes nothing
// every record is read through agile-records.mjs under the agile lock, as the wave's read is, so a half-finished write is finished first
'use strict';

import { readSprint, readStory, underAgileLock } from './agile-records.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */
/** @typedef {{line: string, ruling: string, showed: string}} Line */

/** The acceptance line as `recordStoryResult` writes it into the result: each run of whitespace one space, the ends trimmed. @param {string} s */
const flat = (s) => s.replace(/\s+/g, ' ').trim();

/**
 * A story's acceptance lines with each ruling and what its check showed, read from the result `recordStoryResult` wrote: one numbered line for each acceptance line,
 * in the record's order, `<n>. <ruling>: <flattened line> - <what the check showed>`. A line is matched by its flattened text and never split on the dash, since a line
 * can hold one. Without a result the lines carry no ruling. A result that doesn't pair line for line is answered whole as text with the lines unpaired, never guessed at.
 * @param {string[]} acceptance @param {string} result
 * @returns {{lines: Line[], paired: boolean, result_text: string}}
 */
function checks(acceptance, result) {
  const bare = acceptance.map((line) => ({ line, ruling: '', showed: '' }));
  if (result === '') return { lines: bare, paired: false, result_text: '' };
  const written = result.split('\n');
  /** @type {Line[]} */
  const lines = [];
  if (written.length === acceptance.length) {
    for (const [i, line] of acceptance.entries()) {
      const ruling = ['pass', 'fail'].find((r) => written[i].startsWith(`${i + 1}. ${r}: ${flat(line)} - `));
      if (ruling === undefined) break;
      const showed = written[i].slice(`${i + 1}. ${ruling}: ${flat(line)} - `.length);
      if (showed === '') break;
      lines.push({ line, ruling, showed });
    }
  }
  return lines.length === acceptance.length && acceptance.length > 0 ? { lines, paired: true, result_text: '' } : { lines: bare, paired: false, result_text: result };
}

/**
 * Everything the review of one sprint shows, for a sprint in any state: its number, status and outcome, its `done_when` entries exactly as its file holds them (D-08), and one
 * entry for each story in the sprint's order. `not_done` names the stories that aren't done, so a workflow never works that out itself.
 * @param {string} agile @param {string} sprint a sprint's number as the call spelled it
 */
export function sprintReview(agile, sprint) {
  return underAgileLock(agile, () => {
    const had = readSprint(agile, sprint);
    if (had.ok === false) return had;
    const { number, status, review, done_when, stories: ids } = had.record;
    const stories = [];
    for (const id of ids) {
      const got = readStory(agile, id);
      if (got.ok === false) return got;
      const r = got.record;
      stories.push({ id, delivers: r.delivers, status: r.status, held: r.held, no_commit: r.no_commit, acceptance: checks(r.acceptance, r.result) });
    }
    return { ok: /** @type {const} */ (true), sprint: number, status, review, done_when, stories, not_done: stories.filter((s) => s.status !== 'done').map((s) => s.id) };
  });
}
