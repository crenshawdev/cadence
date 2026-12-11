// @ts-check
// agile-step.mjs - names the agile path's next step (D-24) from its records and writes nothing: the open sprint's build, review or retrospective (a building sprint reaches its review by D-14's rule),
// else sprint planning when a ready story can be planned, else refinement when an item, a backlog story or a ready story that can't be planned waits (D-34: it is held, or builds on a story that isn't done or plannable), else nothing
// it reads under the agile lock as `story show` does, so a half-finished write is finished first; it never moves the old capture file in
// D-26: a sprint with an outcome answers review until its review has finished, and `reviewStanding` is the one rule that says so, for `step` and for `sprint standing`; this file runs no git child, so agile.mjs hands the git reads over
'use strict';

import { lstatSync } from 'node:fs';
import { oldCaptureFile, validItemId } from './agile-paths.mjs';
import { copyOf, notDone, readBacklogOrSeed, readLanding, readSprint, readStory, reviewBlockers, sprintNumbers, underAgileLock } from './agile-records.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */
/** @typedef {{ok: true, step: 'build' | 'review' | 'retrospective', sprint: number} | {ok: true, step: 'sprint-planning' | 'refinement' | 'nothing'}} Step */

/**
 * The git reads D-26's rule makes, handed over by agile.mjs. Each answers its value or a refusal, and none writes.
 * `releaseTip` is null when the release branch has no local ref. `tip` is a branch's commit or null, `copyAt` the text of sprint `n`'s record as a commit holds it or null, `holds` whether the release branch holds a commit.
 * `onBranch` is whether HEAD is on a branch, `mergedBack` whether the release branch took the sprint's branch in a merge-back that holds the commit, and `owed` whether git would commit sprint `n`'s record.
 * @typedef {{release: string, releaseTip: string | null, commitDocs: boolean,
 *   tip: (name: string) => {ok: true, sha: string | null} | Refused,
 *   copyAt: (sha: string, n: number) => {ok: true, text: string | null} | Refused,
 *   holds: (sha: string) => {ok: true, held: boolean} | Refused,
 *   onBranch: (name: string) => boolean,
 *   mergedBack: (branch: string, sha: string) => {ok: true, merged: boolean} | Refused,
 *   owed: (n: number) => {ok: true, owed: boolean} | Refused}} ReviewGit
 */

/** @typedef {{ok: true, outcome: string, branch: string, tip: string | null, standing: 'no-outcome' | 'accepted-not-merged' | 'sent-back-not-landed' | 'finished'}} Standing */

/**
 * Where a sprint's review stands, the one rule `step` and `sprint standing` share (D-26). Read from git and stored nowhere.
 * The outcome is the working record's, else the one the sprint's branch committed (D-10), read only while HEAD is off that branch: on it, the working record is the branch's own with what isn't committed yet, so an empty outcome there is one the user cleared.
 * The sprint's branch is the one the record names, else cadence/sprint-<n>.
 * A closed sprint has finished, answered before any git read. An accepted sprint has finished when the release branch holds the branch's tip, or took the branch in a merge-back whose commit the branch's tip still holds (a commit added since stays unmerged), or the branch doesn't exist.
 * A sent-back sprint has finished when its branch is gone and, with the records committed, a copy at the release branch's tip reads in review and sent back (D-33), or no copy is there and git has no record of the sprint to commit.
 * @param {number} n @param {Record<string, any>} rec the working record @param {() => ReviewGit | null | Refused} gitFor null when no branch can be found
 * @returns {Standing | Refused}
 */
export function reviewStanding(n, rec, gitFor) {
  const branch = rec.branch || `cadence/sprint-${n}`;
  if (rec.status === 'closed') return { ok: true, outcome: rec.review, branch, tip: null, standing: 'finished' };
  const git = gitFor();
  if (git !== null && 'ok' in git) return git;
  const reads = /** @type {ReviewGit | null} */ (git);
  /** @type {string | null} */
  let tip = null;
  let outcome = rec.review;
  if (reads !== null) {
    const at = reads.tip(branch);
    if (at.ok === false) return at;
    tip = at.sha;
    if (outcome === '' && tip !== null && !reads.onBranch(branch)) {
      const text = reads.copyAt(tip, n);
      if (text.ok === false) return text;
      const held = text.text === null ? null : copyOf(text.text, n);
      if (held && held.branch === branch) outcome = held.review;
    }
  }
  /** @param {Standing['standing']} standing @returns {Standing} */
  const answer = (standing) => ({ ok: true, outcome, branch, tip, standing });
  if (outcome === '') return answer('no-outcome');
  if (outcome === 'accepted') {
    if (reads === null || tip === null) return answer('finished');
    const held = reads.holds(tip);
    if (held.ok === false) return held;
    if (held.held) return answer('finished');
    const taken = reads.mergedBack(branch, tip);
    return taken.ok === false ? taken : answer(taken.merged ? 'finished' : 'accepted-not-merged');
  }
  if (reads === null) return answer('finished');
  if (tip !== null) return answer('sent-back-not-landed');
  if (!reads.commitDocs || reads.releaseTip === null) return answer('finished');
  const text = reads.copyAt(reads.releaseTip, n);
  if (text.ok === false) return text;
  if (text.text === null) {
    const owed = reads.owed(n);
    return owed.ok === false ? owed : answer(owed.owed ? 'sent-back-not-landed' : 'finished');
  }
  const held = copyOf(text.text, n);
  return answer(held && held.status === 'in-review' && held.review === 'sent-back' ? 'finished' : 'sent-back-not-landed');
}

/** The step of the sprint that's open, the lowest number when several are. @param {string} agile @param {() => ReviewGit | null | Refused} gitFor @returns {Step | Refused | null} null when every sprint is closed */
function sprintStep(agile, gitFor) {
  for (const n of sprintNumbers(agile)) {
    const got = readSprint(agile, n);
    if (got.ok === false) return got;
    const { status, stories } = got.record;
    if (status === 'closed') continue;
    const held = reviewStanding(n, got.record, gitFor);
    if (held.ok === false) return held;
    if (held.outcome !== '') return { ok: true, step: held.standing === 'finished' ? 'retrospective' : 'review', sprint: n };
    if (status === 'planned') return { ok: true, step: 'build', sprint: n };
    if (status === 'building') {
      const blockers = reviewBlockers(agile, stories);
      if (blockers.ok === false) return blockers;
      return { ok: true, step: blockers.blocking.length ? 'build' : 'review', sprint: n };
    }
    return { ok: true, step: 'review', sprint: n };
  }
  return null;
}

/**
 * What a sprint's review stands at, and for a sent-back sprint that isn't landed, the call that comes next (D-26, D-33). Names, never does: it judges nothing a landing call judges. Writes nothing.
 * @param {string} agile @param {string | number} id @param {() => ReviewGit | null | Refused} gitFor
 */
export function sprintStanding(agile, id, gitFor) {
  return underAgileLock(agile, () => {
    const got = readSprint(agile, id);
    if (got.ok === false) return got;
    const n = Number(id);
    const held = reviewStanding(n, got.record, gitFor);
    if (held.ok === false) return held;
    if (held.standing !== 'sent-back-not-landed') return { ok: true, ...held, next: null, landing: null };
    /** @param {string} next @param {Record<string, any> | null} landing */
    const named = (next, landing) => ({ ok: /** @type {const} */ (true), ...held, next, landing });
    if (held.tip === null) return named('records-commit', null);
    const file = readLanding(agile, n);
    if (file.ok === false) return file.reason === 'no-record' ? named('landing-start', null) : file;
    const rec = file.record;
    if (rec.landing_branch === '' || rec.passed !== '') return named('landing-finish', rec);
    if (rec.picked_tip !== '') return named('landing-suite', rec);
    const git = /** @type {ReviewGit} */ (gitFor());
    const at = git.tip(rec.landing_branch);
    if (at.ok === false) return at;
    return named(at.sha !== null && at.sha !== rec.landing_base ? 'landing-pick-settled' : 'landing-pick', rec);
  });
}

/** An old capture file still there holds items nobody has moved into the backlog yet. @param {string} agile */
function oldCaptures(agile) {
  try { lstatSync(oldCaptureFile(agile)); return true; } catch { return false; }
}

/** @param {string} agile @param {() => ReviewGit | null | Refused} [gitFor] the git reads D-26's rule makes; none finds no branch @returns {Step | Refused} */
export function nextStep(agile, gitFor = () => null) {
  return underAgileLock(agile, () => {
    const open = sprintStep(agile, gitFor);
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
