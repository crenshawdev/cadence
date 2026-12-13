// @ts-check
// plan-ranges.mjs - the old path's committed record of each plan's commit range, `phases/<N>/records/ranges.json`
// the risk gate counts these the way it counts an agile story's ranges: committed with both ends, so a record the local
// run record lost can always be run again over them
// pure but for the one file read and write; the caller resolves the ends to full ids and holds the lock
'use strict';

import { lstatSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { atomicWrite, phaseRecordsDir } from './planning-store.mjs';
import { isPlainObject } from './text-util.mjs';

/** The file's name inside a phase's records folder. */
export const RANGES_FILE = 'ranges.json';

const FULL_ID = /^[0-9a-f]{40}([0-9a-f]{24})?$/;

/** @param {string} phaseDir */
export function rangesPath(phaseDir) {
  return join(phaseRecordsDir(phaseDir), RANGES_FILE);
}

/**
 * Every recorded range of the phase as `{plan, first, last, at}`, in the order written, or why the file can't be read.
 * No file is no ranges.
 * @param {string} phaseDir
 * @returns {{ok: true, ranges: {plan: string, first: string, last: string}[]} | {ok: false, detail: string}}
 */
export function readPlanRanges(phaseDir) {
  const file = rangesPath(phaseDir);
  let st = null;
  try { st = lstatSync(file); } catch { return { ok: true, ranges: [] }; }
  if (!st.isFile()) return { ok: false, detail: `${file} is not a regular file` };
  /** @type {any} */
  let parsed;
  try { parsed = JSON.parse(readFileSync(file, 'utf8')); } catch (e) {
    return { ok: false, detail: `${file} is not JSON: ${/** @type {any} */ (e)?.message}` };
  }
  if (!isPlainObject(parsed) || !Array.isArray(parsed.ranges)) return { ok: false, detail: `${file} holds no ranges list` };
  for (const [i, r] of parsed.ranges.entries()) {
    if (!isPlainObject(r) || typeof r.plan !== 'string' || !r.plan || !FULL_ID.test(r.first) || !FULL_ID.test(r.last)) {
      return { ok: false, detail: `${file} ranges[${i}] is not a plan key with two full commit ids` };
    }
  }
  return { ok: true, ranges: parsed.ranges.map((r) => ({ plan: r.plan, first: r.first, last: r.last, ...(typeof r.at === 'string' ? { at: r.at } : {}) })) };
}

/**
 * Add one closed range for a plan, stamped `at` so the gate can bound it by the phase's cycle. A range already there is
 * not written twice, and an empty one (both ends the same commit) is not written at all: nothing landed.
 * @param {string} phaseDir @param {string} plan @param {string} first @param {string} last @param {string} at ISO time
 * @returns {{ok: true, recorded: boolean, why?: string} | {ok: false, detail: string}}
 */
export function addPlanRange(phaseDir, plan, first, last, at) {
  if (first === last) return { ok: true, recorded: false, why: 'empty' };
  const had = readPlanRanges(phaseDir);
  if (had.ok === false) return had;
  if (had.ranges.some((r) => r.plan === plan && r.first === first && r.last === last)) return { ok: true, recorded: false, why: 'already' };
  atomicWrite(rangesPath(phaseDir), `${JSON.stringify({ ranges: [...had.ranges, { plan, first, last, at }] }, null, 2)}\n`);
  return { ok: true, recorded: true };
}
