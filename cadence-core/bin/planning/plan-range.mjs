// @ts-check
// planning/plan-range.mjs - `plan-range`: record one plan's closed commit range in its phase's committed ranges file
// called once a plan's executor is back, with the pre-plan HEAD as --first; the risk gate counts what this writes
'use strict';

import { lstatSync } from 'node:fs';
import { join } from 'node:path';
import { fail, ok, phaseGuard, resolveRange, riskRef } from './core.mjs';
import { requirePlanKey } from '../lib/plan-key.mjs';
import { addPlanRange, rangesPath } from '../lib/plan-ranges.mjs';
import { ensurePhaseRecordsDir, withPlanningFileLock } from '../lib/planning-store.mjs';

function cmdPlanRange(dir, opts) {
  const parsed = phaseGuard('plan-range', dir, opts.phase, 'plan-range needs --phase <N>',
    'pass --phase <N> for the phase the plan belongs to, then re-run - nothing was recorded',
    're-run with one of the two spellings the detail names - nothing was recorded');
  if (!parsed) return;
  const plan = requirePlanKey(opts.plan);
  if (!plan.ok) {
    return fail('bad-args', 'plan-range needs --plan <k>, the worker key the plan ran under',
      'pass the plan number, or the key a fix pass ran under (`1-fix`), then re-run - nothing was recorded');
  }
  const first = riskRef(opts.first);
  const last = riskRef(opts.last);
  if (!first || !last) {
    return fail('bad-args', 'plan-range needs --first <ref> and --last <ref>, neither opening with `-`',
      'pass the pre-plan HEAD as --first and HEAD as --last, then re-run - nothing was recorded');
  }
  const phaseDir = join(dir, 'phases', parsed.raw);
  let st = null;
  try { st = lstatSync(phaseDir); } catch { /* judged below */ }
  if (!st || !st.isDirectory()) {
    return fail('bad-args', `plan-range: ${phaseDir} is not a phase folder`,
      'name a phase that has a folder under phases/, then re-run - nothing was recorded');
  }
  // full ids, so the gate matches a record's ends without a git read and a clone answers the same
  const ends = resolveRange(first, last);
  if (!ends.ok) {
    return fail('unresolved-range', ends.error, 'name a --first and --last this repository can resolve, then re-run - nothing was recorded');
  }
  // the lock sits beside the file, so its folder has to be there first
  ensurePhaseRecordsDir(phaseDir);
  const done = withPlanningFileLock(rangesPath(phaseDir), () => addPlanRange(phaseDir, plan.key, ends.base, ends.head, new Date().toISOString()), 'ranges-locked');
  if (done.ok === false) return fail(done.reason, done.detail, 'another call holds the ranges file; re-run once it is done - nothing was recorded');
  if (done.value.ok === false) return fail('unreadable-ranges', done.value.detail, 'repair the ranges file the detail names, then re-run - nothing was recorded');
  return ok({ phase: parsed.raw, plan: plan.key, first: ends.base, last: ends.head, recorded: done.value.recorded, ...(done.value.why ? { why: done.value.why } : {}) });
}

export { cmdPlanRange };
