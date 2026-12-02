// @ts-check
// agile-ready.mjs - what sprint planning shows: the ready stories in backlog order, each with its size, epic and builds-on
// reads and writes nothing itself; every record read goes through agile-records.mjs, so the listing is read-only
'use strict';

import { validItemId } from './agile-paths.mjs';
import { notDone, readBacklogOrSeed, readStory, underAgileLock } from './agile-records.mjs';

/**
 * Every ready story in the backlog's order, a story below an uncut item included (D-18). `problem` names each story one builds on
 * that is neither done nor in this listing, with its status, and is empty when there is none. No total, no score, no cap.
 * A story in the order that doesn't read valid refuses with the reason and detail the read gave.
 * @param {string} agile
 */
export function readyListing(agile) {
  return underAgileLock(agile, () => {
    const had = readBacklogOrSeed(agile);
    if (had.ok === false) return had;
    /** @type {Record<string, any>[]} */
    const ready = [];
    for (const id of had.backlog.order) {
      if (validItemId(id)) continue;
      const got = readStory(agile, id);
      if (got.ok === false) return got;
      if (got.record.status === 'ready') ready.push(got.record);
    }
    const listed = new Set(ready.map((r) => r.id));
    const stories = ready.map((r) => {
      const waiting = notDone(agile, r.builds_on.filter((/** @type {string} */ b) => !listed.has(b)));
      return {
        id: r.id, delivers: r.delivers, size: r.size, epic: r.epic, builds_on: r.builds_on,
        problem: waiting.length ? `builds on ${waiting.join(', ')}, which ${waiting.length === 1 ? "isn't" : "aren't"} done or in this listing` : '',
      };
    });
    return { ok: /** @type {const} */ (true), stories };
  });
}
