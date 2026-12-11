// @ts-check
// planning/deferred-record.mjs - `deferred record`: the queue member a gate resolved `deferred` leaves behind
'use strict';

import { join, relative } from 'node:path';
import { fail, fireHome, fireIdentity, firePayload, fireRange, fireTargetTaken, judgeRepo, ok } from './core.mjs';
import { buildQueue, queueName } from '../lib/deferred-queue.mjs';
import { onAgilePath } from '../lib/project-homes.mjs';
import { atomicWrite, makeDir } from '../lib/planning-store.mjs';

// the opposite of the adjudication record: that says a fire was judged, this says it wasn't yet
function cmdDeferredRecord(dir, opts) {
  const id = fireIdentity('deferred record', dir, opts);
  if (!id) return;
  const { n, trigger, discriminator, round, base, head, task, story } = id;
  // the old path's land reads the phase homes alone, so a member under a task slug there would never be answered
  if (task !== undefined && !onAgilePath(dir)) {
    return fail('task-not-agile', `deferred record --task ${task}: a task's queue member is read on the agile path only, and this project is on the old one`,
      'record the fire under its phase, with --phase and no --task - nothing was queued');
  }

  // before the payload is read or the range resolved: the value reaches `git -C`
  const clone = judgeRepo('deferred record', dir, opts);
  if (!clone.ok) return;

  // a file, as for the adjudication record: one stray quote in a heredoc makes verbatim reviewer text unparseable
  const payload = firePayload(opts,
    'deferred record needs --payload <file> - the reviewer\'s returned object is a '
    + 'FILE, never inline JSON and never stdin',
    'pass --payload <path> naming the file the fire already wrote - the same object that went'
    + ' into the sibling REVIEW-<trigger>-<discriminator>.md');
  if (!payload.ok) return;
  const queued = buildQueue(payload.value);
  if (!queued.ok) {
    return fail('bad-payload', queued.detail,
      'repair the payload file at the point the detail names, then re-run - nothing was queued, and'
      + ' an unqueued finding is one /cad-land will never see');
  }

  // resolved, never the caller's spelling: land time is another session, where HEAD names a different commit
  // an unresolvable range refuses, since a head that can't be checked out can't be triaged
  // with --repo both refs resolve in the clone; the member still lands in the project
  const range = fireRange(n, base, head, clone.top);
  if (!range) return;

  const pdir = fireHome(dir, n, 'queue member', task, story);
  if (!pdir) return;

  const name = queueName(trigger, discriminator, round);
  const file = join(pdir, name);
  // derived like the record's: a capped re-arm's round-2 member goes into whichever home the round-1 member is in
  const rel = relative(dir, file);
  // refused, never overwritten, like the record beside it: forgetting --round on a re-arm would silently drop a round
  if (fireTargetTaken(dir, file, round, 'queue')) return;

  // committed, since trace.jsonl is gitignored and dropped at uat_verdict complete, a queue there would evaporate
  const record = {
    phase: n,
    trigger,
    discriminator,
    round,
    // both spellings and both ids, like the adjudication record: spelling for the caller, id for the range's identity
    base,
    head,
    base_id: range.base,
    head_id: range.head,
    // the clone the two ids belong to, absent for the project's own repository, as on the adjudication record
    ...(clone.repo === null ? {} : { repo: clone.repo }),
    // verbatim, not counted: /cad-milestone deletes the sibling REVIEW file, so a bare count would be untriageable
    findings: queued.findings,
  };
  // no adjudication record, no fourth ruling: a finding with no ruling is a refusal, so RULINGS stays at three
  makeDir(pdir);
  atomicWrite(file, `${JSON.stringify(record, null, 2)}\n`);

  return ok({
    phase: n,
    trigger,
    discriminator,
    round,
    record: rel,
    base,
    head,
    base_id: range.base,
    head_id: range.head,
    ...(clone.repo === null ? {} : { repo: clone.repo }),
    findings: queued.findings.length,
  });
}

export { cmdDeferredRecord };
