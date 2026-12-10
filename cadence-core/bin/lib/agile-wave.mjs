// @ts-check
// agile-wave.mjs - the stories a sprint builds now (D-19, D-20), from its records alone; it writes nothing
// the story form of plan-overlap and D-20's wave call in one: a wave of ready stories that build on nothing unfinished and share no file, or the unfinished
// stories a stopped run left, and never both. A held story (D-31) never joins a wave, and a story that builds on it says so
// either answer names each held story and each other story left out, so a workflow reports them without reading a record
// it reads under the agile lock as `story show` does, so a half-finished write is finished first
'use strict';

import { intersects } from './lease-grammar.mjs';
import { notDone, readSprint, readStory, underAgileLock } from './agile-records.mjs';
import { sprintFile, storyRecord } from './agile-paths.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */
/** @typedef {{id: string, status: string, files: string[], file: string, planned: boolean}} Member */

/**
 * @param {string} agile @param {Record<string, any>} rec
 * @returns {Member}
 */
const member = (agile, rec) => ({ id: rec.id, status: rec.status, files: rec.files, file: storyRecord(agile, rec.id), planned: rec.planned });

/**
 * The wave of one sprint. `kind` is `unfinished` when a story of the sprint is in-progress or in review: those stories, in the sprint's order, and no
 * ready one (D-20). Otherwise it is `wave`: the ready stories, in the sprint's order, that build on nothing unfinished, are not held and share no file with
 * a story already in the wave. Each story left out says why; in an unfinished answer that is each held story with its reason and each other ready story
 * waiting for the unfinished ones. A wave with no story and nothing left out means every story is done.
 * @param {string} agile @param {string} sprint a sprint's number as the call spelled it
 * @returns {{ok: true, kind: 'unfinished' | 'wave', sprint: number, sprint_status: string, sprint_file: string, stories: Member[], left_out: Record<string, any>[]} | Refused}
 */
export function sprintWave(agile, sprint) {
  return underAgileLock(agile, () => {
    const had = readSprint(agile, sprint);
    if (had.ok === false) return had;
    const { number, status, stories: ids } = had.record;
    if (status !== 'planned' && status !== 'building') {
      return { ok: false, reason: 'sprint-not-open', detail: `sprint ${number} is ${status}, and only a planned or building sprint builds`,
        hint: 'name a planned or building sprint, then re-run; nothing was written' };
    }
    const records = [];
    for (const id of ids) {
      const got = readStory(agile, id);
      if (got.ok === false) return got;
      records.push(got.record);
    }
    const base = { ok: /** @type {const} */ (true), sprint: number, sprint_status: status, sprint_file: sprintFile(agile, number) };
    const unfinished = records.filter((r) => r.status === 'in-progress' || r.status === 'review');
    /** A story that can't build whatever else is going on: not ready, or held (D-31). */
    const setAside = (/** @type {Record<string, any>} */ r) => {
      if (r.status !== 'ready') return { id: r.id, held: false, reason: `${r.id} is ${r.status}, not ready`, waits_on: [], held_on: [], shares: [] };
      if (r.held !== '') return { id: r.id, held: true, reason: `${r.id} is held for the sprint's review: ${r.held}`, waits_on: [], held_on: [], shares: [] };
      return null;
    };
    if (unfinished.length) {
      // a resume run names a held story without planning it again (D-31), and every other ready story waits for the unfinished ones (D-20)
      const open = unfinished.map((r) => r.id);
      const waiting = records.filter((r) => r.status !== 'done' && !open.includes(r.id)).map((r) => setAside(r) ?? {
        id: r.id, held: false, reason: `${r.id} waits for ${open.join(', ')} to finish`, waits_on: open, held_on: [], shares: [] });
      return { ...base, kind: 'unfinished', stories: unfinished.map((r) => member(agile, r)), left_out: waiting };
    }

    /** @type {Record<string, any>[]} */
    const wave = [];
    /** @type {Record<string, any>[]} */
    const leftOut = [];
    for (const r of records) {
      if (r.status === 'done') continue;
      const aside = setAside(r);
      if (aside) { leftOut.push(aside); continue; }
      const waiting = notDone(agile, r.builds_on);
      const waitsOn = r.builds_on.filter((/** @type {string} */ b) => waiting.some((w) => w.startsWith(`${b} (`)));
      const heldOn = waitsOn.filter((/** @type {string} */ b) => {
        const got = readStory(agile, b);
        return got.ok && got.record.held !== '';
      });
      /** @type {{with: string, path: string, theirs: string}[]} */
      const shares = [];
      for (const w of wave) {
        for (const f of r.files) {
          for (const g of w.files) if (intersects(f, g)) shares.push({ with: w.id, path: f, theirs: g });
        }
      }
      if (!waitsOn.length && !shares.length) { wave.push(r); continue; }
      const why = [
        ...waitsOn.map((/** @type {string} */ b) => `builds on ${waiting.find((w) => w.startsWith(`${b} (`))}${heldOn.includes(b) ? ', which is held' : ''}`),
        ...shares.map((s) => `shares ${s.path === s.theirs ? s.path : `${s.path} with ${s.theirs}`} with ${s.with}`),
      ];
      leftOut.push({ id: r.id, held: false, reason: `${r.id} ${why.join('; ')}`, waits_on: waitsOn, held_on: heldOn, shares });
    }
    return { ...base, kind: 'wave', stories: wave.map((r) => member(agile, r)), left_out: leftOut };
  });
}
