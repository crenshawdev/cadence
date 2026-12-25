// @ts-check
// agile-carry.mjs - the highest IDs an old project's requirements file handed on, which the next ID of a prefix counts past. Pure
'use strict';

import { isRequirementId, normalize } from './planning-files.mjs';
import { fenceScanner } from './text-util.mjs';

/** The heading over the highest ID of each prefix the old file used, which the next ID of a prefix counts past. */
export const HIGHEST_HEADING = '## Highest IDs carried from the old path';

/** Where an ID's number starts: `XX-` of `XX-03`, `#` of `#41`. @param {string} id */
function prefixOf(id) {
  return /^(.+-|#)\d+$/.exec(id)?.[1] ?? null;
}

/**
 * The highest of `ids` for each prefix, one per prefix, in the order the prefixes first come. A number that isn't a safe integer
 * can't be counted past, so it is left out.
 * @param {string[]} ids @returns {string[]}
 */
export function highestIds(ids) {
  /** @type {Map<string, {id: string, n: number}>} */
  const top = new Map();
  for (const id of ids) {
    const prefix = prefixOf(id);
    const n = prefix === null ? Number.NaN : Number(id.slice(prefix.length));
    if (prefix !== null && Number.isSafeInteger(n) && n >= (top.get(prefix)?.n ?? -1)) top.set(prefix, { id, n });
  }
  return [...top.values()].map((t) => t.id);
}

/** The IDs listed under that heading, in file order; none for a text without it. @param {string} text @returns {string[]} */
export function readHighest(text) {
  const lines = normalize(text).split('\n');
  const fenced = fenceScanner();
  const start = lines.findIndex((l) => !fenced(l) && l.trimEnd() === HIGHEST_HEADING);
  /** @type {string[]} */
  const ids = [];
  if (start < 0) return ids;
  for (const line of lines.slice(start + 1)) {
    if (/^## /.test(line)) break;
    const id = /^- (\S+)$/.exec(line)?.[1];
    if (id !== undefined && isRequirementId(id)) ids.push(id);
  }
  return ids;
}
