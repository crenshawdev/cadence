// @ts-check
// planning/deferred-list.mjs - `deferred list`: what is still queued, the one derivation every reader of it runs
'use strict';

import { existsSync } from 'node:fs';
import { fail, ok, readQueue } from './core.mjs';
import { emit } from '../lib/seam-io.mjs';

// membership is a `DEFERRED-<trigger>-<discriminator>[-r<round>].json` with no ADJUDICATION sibling beside it
// a missing record alone isn't enough: every advisory fire also leaves a REVIEW file with none
function cmdDeferredList(dir) {
  if (!existsSync(dir)) return fail('no-planning-dir', `${dir} not found`, '/cad-agile');
  // no finding bodies cross this seam, only counts and identities, so the land refusal can print the answer directly
  const q = readQueue(dir);
  if (q.unreadable.length) {
    // an unprovable queue isn't an empty one: "nothing deferred" about unreadable input is a fail-open arm, so ok:false
    // the counts ride along so the operator sees what was provable
    return emit({
      ok: false,
      reason: 'unprovable-queue',
      detail: `${q.unreadable.length} path(s) under ${dir} could not be read, so the queue `
        + `cannot be proven empty: ${q.unreadable.map((u) => u.path).join(', ')}`,
      hint: 'make them readable and re-run - an unreadable queue refuses a land exactly as a member does',
      ...q,
    });
  }
  return ok(q);
}

export { cmdDeferredList };
