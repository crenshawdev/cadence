// @ts-check
// agile-ready.mjs - what sprint planning shows: the ready stories above the first item that isn't split, in backlog order, each with its size, epic and builds-on
// reads and writes nothing itself; every record read goes through agile-records.mjs, so the listing is read-only
'use strict';

import { validItemId, validStoryId } from './agile-paths.mjs';
import { heldRefusal, notDone, notReadyRefusal, readBacklogOrSeed, readStory, setBuildsOnRefusal, storiesRefusal, underAgileLock } from './agile-records.mjs';

/**
 * The backlog's order read from the top, stopping at the first item that isn't split into stories (BL- ID), and what that read found. The one reading `readyListing` and `nextStep` share. Run it inside `underAgileLock`.
 * `stories` is every ready, unheld story above that item, in order. `problem` names each story one builds on that is neither done nor in `stories`, with its status, and is empty when there is none: a story can be planned when it is empty.
 * `reachedItem` is whether the read stopped at an item. `open` is whether a story it read is ready (a held one too) or in backlog status. A story that doesn't read valid refuses with the reason and detail the read gave.
 * @param {string} agile
 */
export function readOrder(agile) {
  const had = readBacklogOrSeed(agile);
  if (had.ok === false) return had;
  /** @type {Record<string, any>[]} */
  const ready = [];
  let reachedItem = false;
  let open = false;
  for (const id of had.backlog.order) {
    if (validItemId(id)) { reachedItem = true; break; }
    const got = readStory(agile, id);
    if (got.ok === false) return got;
    if (got.record.status === 'ready' || got.record.status === 'backlog') open = true;
    if (got.record.status === 'ready' && got.record.held === '') ready.push(got.record);
  }
  const listed = new Map(ready.map((r) => [r.id, r]));
  const stories = ready.map((r) => {
    const seen = new Set([r.id]);
    /** @type {string[]} */
    const waiting = [];
    /** @param {string} id @param {string[]} chain */
    function visit(id, chain) {
      if (seen.has(id)) return;
      seen.add(id);
      const link = listed.get(id);
      if (link) {
        for (const dependency of link.builds_on) visit(dependency, [...chain, id]);
      } else {
        for (const missing of notDone(agile, [id])) waiting.push([...chain, missing].join(' -> '));
      }
    }
    for (const id of r.builds_on) visit(id, []);
    return {
      id: r.id, delivers: r.delivers, size: r.size, epic: r.epic, builds_on: r.builds_on,
      problem: waiting.length ? `builds on ${waiting.join(', ')}, which ${waiting.length === 1 ? "isn't" : "aren't"} done or in this listing` : '',
    };
  });
  return { ok: /** @type {const} */ (true), stories, reachedItem, open };
}

/**
 * The ready stories above the first item that isn't split, in the backlog's order, a held one left out (D-12), a story below that item left out too and still pickable by its ID, since `checkSet` has no rule about the order.
 * Each has its size, epic, builds-on and `problem` (see `readOrder`). No total, no score, no cap.
 * @param {string} agile
 */
export function readyListing(agile) {
  return underAgileLock(agile, () => {
    const read = readOrder(agile);
    return read.ok === false ? read : { ok: /** @type {const} */ (true), stories: read.stories };
  });
}

/**
 * The story IDs a `--set` value carries: comma separated, each a story ID, none twice.
 * @param {string} text @returns {{ok: true, ids: string[]} | {ok: false, reason: string, detail: string, hint: string}}
 */
export function parseSet(text) {
  const ids = text.split(',').map((s) => s.trim());
  const bad = ids.find((id) => !validStoryId(id));
  const twice = ids.find((id, i) => ids.indexOf(id) !== i);
  const detail = bad !== undefined ? `${JSON.stringify(bad)} is not a story ID like ST-1` : twice !== undefined ? `${twice} is listed twice` : '';
  if (detail) return { ok: false, reason: 'bad-set', detail, hint: 'give --set story IDs separated by commas, each once, then re-run; nothing was written' };
  return { ok: true, ids };
}

/**
 * The rules `makeSprint` runs before it writes, run on a set: the stories that name an epic name one epic, every story is ready and unheld, and none
 * builds on a story that is neither done nor in the set (D-09). Answers the set's epic, empty when every story is standalone. It writes nothing.
 * @param {string} agile @param {string[]} ids
 */
export function checkSet(agile, ids) {
  return underAgileLock(agile, () => {
    let epic = '';
    for (const id of ids) {
      const got = readStory(agile, id);
      if (got.ok && got.record.epic !== '') { epic = got.record.epic; break; }
    }
    const refused = storiesRefusal(agile, epic, ids, null) ?? notReadyRefusal(agile, ids) ?? heldRefusal(agile, ids) ?? setBuildsOnRefusal(agile, ids);
    return refused ?? { ok: /** @type {const} */ (true), epic, stories: ids };
  });
}
