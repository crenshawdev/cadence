// @ts-check
// agile-step.mjs - names the agile path's next step (D-24) from its records and writes nothing: the open sprint's build, review or retrospective,
// else sprint planning when a ready story waits, else refinement when an item or a backlog story waits, else nothing
// it reads under the agile lock as `story show` does, so a half-finished write is finished first; it never moves the old capture file in
'use strict';

import { lstatSync } from 'node:fs';
import { oldCaptureFile, validItemId } from './agile-paths.mjs';
import { readBacklogOrSeed, readSprint, readStory, sprintNumbers, underAgileLock } from './agile-records.mjs';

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
      for (const id of stories) {
        const story = readStory(agile, id);
        if (story.ok === false) return story;
        if (story.record.status !== 'done') return { ok: true, step: 'build', sprint: n };
      }
      return { ok: true, step: 'review', sprint: n };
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
    for (const id of had.backlog.order) {
      if (validItemId(id)) { uncut = true; continue; }
      const story = readStory(agile, id);
      if (story.ok === false) return story;
      if (story.record.status === 'ready') return { ok: true, step: 'sprint-planning' };
      if (story.record.status === 'backlog') uncut = true;
    }
    return { ok: true, step: uncut ? 'refinement' : 'nothing' };
  });
}
