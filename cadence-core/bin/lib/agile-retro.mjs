// @ts-check
// agile-retro.mjs - what a sprint's retrospective shows (D-22): the Evidence a write would store; it writes nothing
// Evidence is the script's, never the model's (D-09): each story's results, marks, commit count and findings come from the readers the review uses (D-17), and the run record's dispatch figures from `renderTrace`
// no git child is run here: agile.mjs hands the two git reads over, as it hands `reviewStanding` its reads
'use strict';

import { closeSync, fstatSync, openSync, readSync, statSync } from 'node:fs';
import { resolve } from 'node:path';
import { readSprintReview } from './agile-review.mjs';
import { sprintFile } from './agile-paths.mjs';
import { readSprint, readStory, underAgileLock } from './agile-records.mjs';
import { fromRoot } from './project-homes.mjs';
import { CYCLE, MAX_TRACE_BYTES, key, renderTrace, tracePath } from './trace.mjs';
import { isPlainObject } from './text-util.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */
/**
 * What agile.mjs hands over. `planning` is the planning folder, which the run record and the sprint's key are read from. `repo` answers why the project has no repository, or null when it has one.
 * `count` answers the commits one closed range holds, or why git can't read it.
 * @typedef {{planning: string, repo: () => string | null, count: (range: {first: string, last: string}) => {count: number} | {unread: string}}} Reads
 */

/** @param {Record<string, any>[]} fires the findings of these fires, counted by mark */
function tally(fires) {
  /** @type {Record<string, number>} */
  const counts = { refuted: 0, fixed: 0, survived: 0, deferred: 0 };
  for (const f of fires) for (const x of f.findings) counts[x.mark]++;
  return counts;
}

/**
 * A story's own commits over its closed ranges: an open range counts as absent, and a range git can't read, or a project with no repository, leaves the count unread and never 0.
 * @param {{first: string, last: string}[]} ranges @param {Reads} reads @param {string | null} noRepo
 * @returns {{commits: number | null, commits_unread: string}}
 */
function commitsOf(ranges, reads, noRepo) {
  if (noRepo !== null) return { commits: null, commits_unread: noRepo };
  let sum = 0;
  for (const [i, range] of ranges.entries()) {
    if (range.last === '') continue;
    const got = reads.count(range);
    if ('unread' in got) return { commits: null, commits_unread: `range ${i + 1} (${range.first.slice(0, 10)}..${range.last.slice(0, 10)}): ${got.unread}` };
    sum += got.count;
  }
  return { commits: sum, commits_unread: '' };
}

/** The run record's lines as the reader sees them, up to the size bound. @param {string} file @returns {string[]} */
function traceLines(file) {
  const fd = openSync(file, 'r');
  try {
    const size = fstatSync(fd).size;
    const buf = Buffer.alloc(Math.min(size, MAX_TRACE_BYTES));
    const read = readSync(fd, buf, 0, buf.length, 0);
    const lines = buf.subarray(0, read).toString('utf8').split('\n');
    // past the bound the last line is a partial one
    if (size > MAX_TRACE_BYTES) lines.pop();
    return lines;
  } finally { closeSync(fd); }
}

/**
 * Whether a cycle boundary dropped events this sprint had gathered: `renderTrace` starts a phase's read after the newest one and says nothing, so the record is walked here.
 * @param {string} file @param {string} wanted the sprint's key
 */
function cutByCycle(file, wanted) {
  let lines;
  try { lines = traceLines(file); } catch { return false; }
  let gathered = false;
  let cut = false;
  for (const raw of lines) {
    let e;
    try { e = JSON.parse(raw); } catch { continue; }
    if (!isPlainObject(e)) continue;
    if (e.family === 'lifecycle' && e.event === CYCLE) {
      if (gathered) cut = true;
      gathered = false;
    } else if (key(e.phase) === wanted) gathered = true;
  }
  return cut;
}

/**
 * The run record's dispatch figures for one sprint, through `renderTrace` on the sprint file's path from the planning folder, the key an agile run files its events under. With no record file
 * there is no role row and no figure, so nothing reads as zero. A capped, rotated or cut record is said so, since fewer dispatches would otherwise read as a quiet sprint.
 * @param {string} planning @param {string} sprint
 */
function runRecord(planning, sprint) {
  const file = tracePath(planning);
  try { statSync(file); } catch { return { present: false, capped: false, rotated: false, cut: false, roles: {} }; }
  const out = renderTrace(planning, sprint);
  return { present: true, capped: out.capped, rotated: out.rotated !== undefined, cut: cutByCycle(file, sprint), roles: out.roles };
}

/**
 * The Evidence a retrospective of sprint `id` would store, for a sprint in any state. Takes no lock: the caller holds the agile one, so the write can work Evidence out inside its own.
 * @param {string} agile @param {string | number} id @param {Reads} reads
 */
export function retroEvidence(agile, id, reads) {
  const review = readSprintReview(agile, String(id));
  if (review.ok === false) return review;
  // the key a sprint's events and fires carry: its file's path from the planning folder
  const sprintKey = fromRoot(reads.planning, resolve(sprintFile(agile, review.sprint)));
  const noRepo = reads.repo();
  const stories = [];
  for (const s of review.stories) {
    const got = readStory(agile, s.id);
    if (got.ok === false) return got;
    const mine = s.fires.filter((f) => f.phase === sprintKey);
    stories.push({ id: s.id, status: s.status, held: s.held, no_commit: s.no_commit, acceptance: s.acceptance, ...commitsOf(got.record.range, reads, noRepo),
      findings: { own: tally(mine), other_sprints: tally(s.fires.filter((f) => !mine.includes(f))) } });
  }
  const back = review.not_done;
  return { ok: /** @type {const} */ (true), evidence: {
    sprint: review.sprint, outcome: review.review, stories, sprint_findings: tally(review.sprint_fires),
    sent_back: review.review === 'sent-back' ? { went_back: back, held: stories.filter((s) => back.includes(s.id) && s.held !== '').map((s) => s.id) } : null,
    unreadable: review.unreadable, run_record: runRecord(reads.planning, sprintKey) } };
}

/**
 * A sprint's retrospective, read-only: the Evidence a write would store now, for a sprint in any state. Refused for a missing or malformed sprint number and a sprint with no record.
 * @param {string} agile @param {string} id @param {Reads} reads
 */
export function sprintRetro(agile, id, reads) {
  return underAgileLock(agile, () => {
    const had = readSprint(agile, id);
    if (had.ok === false) return had;
    const got = retroEvidence(agile, id, reads);
    return got.ok === false ? got : { ok: /** @type {const} */ (true), written: /** @type {const} */ (false), evidence: got.evidence };
  });
}
