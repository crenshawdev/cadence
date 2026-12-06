// @ts-check
// agile-retro-write.mjs - writes one sprint's retrospective and its Change next items in one locked, journaled write (D-18, D-19)
// agile.mjs only dispatches here; retro.json and backlog.json go down together through the record library's journal, so a stop leaves a journal the next locked call finishes
// the model's payload holds What went well, What could we do better and Change next and never Evidence, which this script works out inside the lock (D-09)
'use strict';

import { lstatSync } from 'node:fs';
import { addItem } from './agile-backlog.mjs';
import { backlogFile, sprintRetroFile } from './agile-paths.mjs';
import { retroEvidence, validLink } from './agile-retro.mjs';
import { moveOldCaptures, readBacklogOrSeed, readSprint, underAgileLock, writeTogether } from './agile-records.mjs';
import { reviewStanding } from './agile-step.mjs';
import { isPlainObject } from './text-util.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */

const KEYS = ['went_well', 'do_better', 'change_next'];

/** @param {string} detail @param {string} [reason] @returns {Refused} */
const no = (detail, reason = 'invalid') => ({ ok: false, reason, detail });

/** What a payload holds wrong, or null: Evidence, an unknown or missing key, or a list of the wrong kind. @param {unknown} input */
function payloadProblem(input) {
  if (!isPlainObject(input)) return 'the payload is not a JSON object';
  const top = /** @type {Record<string, any>} */ (input);
  if ('evidence' in top) return 'the payload holds evidence, and the script writes Evidence, so leave it out';
  for (const k of Object.keys(top)) if (!KEYS.includes(k)) return `the payload has a field that isn't set here: ${k}`;
  for (const k of KEYS) if (!(k in top)) return `the payload lacks the field ${k}`;
  for (const k of ['went_well', 'do_better']) if (!Array.isArray(top[k]) || !top[k].every((/** @type {unknown} */ x) => typeof x === 'string')) return `${k} must be a list of text`;
  if (!Array.isArray(top.change_next)) return 'change_next must be a list of entries';
  for (const [i, e] of top.change_next.entries()) {
    if (!isPlainObject(e) || !('line' in e) || Object.keys(e).some((k) => k !== 'line' && k !== 'repeats')) return `change_next entry ${i + 1} must be an object holding a line and, if it repeats one, repeats`;
    if (typeof e.line !== 'string' || e.line.trim() === '') return `change_next entry ${i + 1} must hold a line of text that is not empty`;
    if ('repeats' in e && !validLink(e.repeats)) return `change_next entry ${i + 1}'s repeats must be an object holding only sprint, a sprint number, and lesson, a position counted from 1`;
  }
  return null;
}

/**
 * Write sprint `id`'s retrospective: `retro.json` holding the sprint's number, the Evidence worked out here, the two lists, and each Change next line with the ID of the backlog item made from it.
 * A line may carry `repeats`, the link to the earlier lesson it repeats (D-14), stored beside it. Each line becomes a rough item named by its text, with no epic and no "done when" lines, at the bottom of the backlog in payload order (D-11, D-19). Every check comes before the first write: the sprint's review has
 * finished by the rule `step` answers from, and no `retro.json` is there, whatever a file at that path holds, so a retrospective is never written twice and no item is added twice (D-16, D-18).
 * @param {string} agile @param {string} id @param {unknown} input
 * @param {() => any} gitFor the git reads `reviewStanding` makes @param {import('./agile-retro.mjs').Reads} reads
 */
export function writeRetro(agile, id, input, gitFor, reads) {
  const bad = payloadProblem(input);
  if (bad) return no(bad);
  const given = /** @type {{went_well: string[], do_better: string[], change_next: {line: string, repeats?: {sprint: number, lesson: number}}[]}} */ (input);
  return underAgileLock(agile, () => {
    const had = readSprint(agile, id);
    if (had.ok === false) return had;
    const n = had.record.number;
    const held = reviewStanding(n, had.record, gitFor);
    if (held.ok === false) return held;
    if (held.standing !== 'finished') return no(`sprint ${n}'s review has not finished (${held.standing}), so it has no retrospective yet`, 'review-not-finished');
    const file = sprintRetroFile(agile, n);
    try { lstatSync(file); return no(`sprint ${n} already has ${file}, and a retrospective is never rewritten`, 'already-written'); } catch (e) {
      if (/** @type {any} */ (e)?.code !== 'ENOENT') return no(`${file} can't be read: ${/** @type {any} */ (e)?.message}`, 'invalid-record');
    }
    const got = retroEvidence(agile, id, reads);
    if (got.ok === false) return got;
    const migrated = moveOldCaptures(agile);
    if (migrated) return migrated;
    const read = readBacklogOrSeed(agile);
    if (read.ok === false) return read;
    let backlog = read.backlog;
    /** @type {Record<string, any>[]} */
    const items = [];
    for (const { line } of given.change_next) {
      const made = addItem(backlog, { name: line, epic: '', done_when: [] });
      if ('reason' in made) return made;
      backlog = made.backlog;
      items.push(made.item);
    }
    const record = { sprint: n, evidence: got.evidence, went_well: given.went_well, do_better: given.do_better,
      change_next: given.change_next.map((e, i) => ({ line: e.line, item: items[i].id, ...(e.repeats ? { repeats: { sprint: e.repeats.sprint, lesson: e.repeats.lesson } } : {}) })) };
    const text = (/** @type {unknown} */ v) => `${JSON.stringify(v, null, 2)}\n`;
    const written = writeTogether(agile, [{ path: file, text: text(record) }, ...(items.length ? [{ path: backlogFile(agile), text: text(backlog) }] : [])]);
    return written.ok === false ? written : { ok: /** @type {const} */ (true), record, items };
  });
}
