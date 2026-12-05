// @ts-check
// agile-step.mjs - names the agile path's next step (D-24) from its records and writes nothing: the open sprint's build, review or retrospective (a building sprint reaches its review by D-14's rule),
// else sprint planning when a ready story can be planned, else refinement when an item, a backlog story or a ready story that can't be planned waits (D-34: it is held, or builds on a story that isn't done or plannable), else nothing
// it reads under the agile lock as `story show` does, so a half-finished write is finished first; it never moves the old capture file in
'use strict';

import { lstatSync } from 'node:fs';
import { oldCaptureFile, validItemId } from './agile-paths.mjs';
import { notDone, readBacklogOrSeed, readSprint, readStory, reviewBlockers, sprintNumbers, underAgileLock } from './agile-records.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */
/** @typedef {{ok: true, step: 'build' | 'review' | 'retrospective', sprint: number} | {ok: true, step: 'sprint-planning' | 'refinement' | 'nothing'}} Step */

/** The step of the sprint that's open, the lowest number when several are. @param {string} agile @returns {Step | Refused | null} null when every sprint is closed */
function sprintStep(agile) {
  for (const n of sprintNumbers(agile)) {
    const got = readSprint(agile, n);
    if (got.ok === false) return got;
    const { status, review, stories } = got.record;
    if (status === 'closed') continue;
    if (status === 'planned') return { ok: true, step: 'build', sprint: n };
    if (status === 'building') {
      const blockers = reviewBlockers(agile, stories);
      if (blockers.ok === false) return blockers;
      return { ok: true, step: blockers.blocking.length ? 'build' : 'review', sprint: n };
    }
    return { ok: true, step: review === '' ? 'review' : 'retrospective', sprint: n };
  }
  return null;
}

/** An old capture file still there holds items nobody has moved into the backlog yet. @param {string} agile */
function oldCaptures(agile) {
  try { lstatSync(oldCaptureFile(agile)); return true; } catch { return false; }
}

/** @param {string} agile @returns {Step | Refused} */
export function nextStep(agile) {
  return underAgileLock(agile, () => {
    const open = sprintStep(agile);
    if (open !== null) return open;
    const had = readBacklogOrSeed(agile);
    if (had.ok === false) return had;
    let uncut = oldCaptures(agile);
    /** @type {Map<string, Record<string, any>>} */
    const stories = new Map();
    for (const id of had.backlog.order) {
      if (validItemId(id)) { uncut = true; continue; }
      const story = readStory(agile, id);
      if (story.ok === false) return story;
      stories.set(id, story.record);
      if (story.record.status === 'backlog') uncut = true;
    }
    // D-34: a ready story can be planned unless it is held or builds on a story that is neither done nor a ready story that can be planned; that covers a held story, a backlog story and any chain to them
    const plannable = new Set([...stories].filter(([, r]) => r.status === 'ready' && r.held === '').map(([id]) => id));
    /** @type {Map<string, boolean>} */
    const doneCache = new Map();
    const done = (/** @type {string} */ b) => doneCache.get(b) ?? doneCache.set(b, notDone(agile, [b]).length === 0).get(b);
    for (let shrank = true; shrank;) {
      shrank = false;
      for (const id of plannable) {
        if (!stories.get(id)?.builds_on.some((/** @type {string} */ b) => !plannable.has(b) && !done(b))) continue;
        plannable.delete(id);
        shrank = true;
      }
    }
    if (plannable.size) return { ok: true, step: 'sprint-planning' };
    if ([...stories.values()].some((r) => r.status === 'ready')) uncut = true;
    return { ok: true, step: uncut ? 'refinement' : 'nothing' };
  });
}
