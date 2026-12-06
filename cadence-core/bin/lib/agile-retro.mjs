// @ts-check
// agile-retro.mjs - what a sprint's retrospective shows (D-22): the Evidence a write would store, and once one is written the stored record rendered for people, and the lessons of the other sprints' retrospectives; it writes nothing
// Evidence is the script's, never the model's (D-09): each story's results, marks, commit count and findings come from the readers the review uses (D-17), and the run record's dispatch figures from `renderTrace`
// a written retrospective is answered from its stored copy and Evidence is never worked out again (D-10), since the run record is local, capped and rotated
// no git child is run here: agile.mjs hands the two git reads over, as it hands `reviewStanding` its reads
'use strict';

import { closeSync, fstatSync, lstatSync, openSync, readFileSync, readSync, statSync } from 'node:fs';
import { resolve } from 'node:path';
import { checks, readSprintReview } from './agile-review.mjs';
import { rulesFile, sprintFile, sprintRetroFile, validItemId, validSprintNumber } from './agile-paths.mjs';
import { readSprint, readStory, sprintNumbers, underAgileLock } from './agile-records.mjs';
import { fromRoot } from './project-homes.mjs';
import { CYCLE, MAX_TRACE_BYTES, key, renderTrace, tracePath } from './trace.mjs';
import { isPlainObject } from './text-util.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */
/**
 * What agile.mjs hands over. `planning` is the planning folder, which the run record and the sprint's key are read from. `repo` answers why the project has no repository, or null when it has one.
 * `count` answers the commits one closed range holds, or why git can't read it.
 * @typedef {{planning: string, repo: () => string | null, count: (range: {first: string, last: string}) => {count: number} | {unread: string}}} Reads
 */

const MARKS = /** @type {const} */ (['refuted', 'fixed', 'survived', 'deferred']);

/** @param {Record<string, any>[]} fires the findings of these fires, counted by mark; a finding with no ruling (an advisory review's) is none of the four and is left out */
function tally(fires) {
  /** @type {Record<string, number>} */
  const counts = { refuted: 0, fixed: 0, survived: 0, deferred: 0 };
  for (const f of fires) for (const x of f.findings) if (MARKS.includes(x.mark)) counts[x.mark]++;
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
    // a send-back cleared the live build off the record and kept it in `went_back`: the Evidence shows what this sprint built and checked
    const gone = got.record.went_back.find((w) => w.sprint === review.sprint);
    const [no_commit, acceptance, range] = gone === undefined ? [s.no_commit, s.acceptance, got.record.range] : [gone.no_commit, checks(got.record.acceptance, gone.result), gone.range];
    stories.push({ id: s.id, status: s.status, held: s.held, no_commit, acceptance, ...commitsOf(range, reads, noRepo),
      findings: { own: tally(mine), other_sprints: tally(s.fires.filter((f) => !mine.includes(f))) } });
  }
  const back = review.not_done;
  return { ok: /** @type {const} */ (true), evidence: {
    sprint: review.sprint, outcome: review.review, stories, sprint_findings: tally(review.sprint_fires),
    sent_back: review.review === 'sent-back' ? { went_back: back, held: stories.filter((s) => back.includes(s.id) && s.held !== '').map((s) => s.id) } : null,
    unreadable: review.unreadable, run_record: runRecord(reads.planning, sprintKey) } };
}

/** @param {string} detail @param {string} reason @returns {Refused} */
const no = (detail, reason) => ({ ok: false, reason, detail });

/** @param {unknown} v */
const texts = (v) => Array.isArray(v) && v.every((x) => typeof x === 'string');

/** @param {unknown} c */
const isTally = (c) => isPlainObject(c) && MARKS.every((m) => Number.isInteger(c[m]));

/**
 * Whether a Change next entry's `repeats` is shaped as a link to an earlier lesson (D-14): exactly a sprint number and a position counted from 1. Whether it names a lesson that exists is the promotion's test.
 * @param {unknown} v
 */
export function validLink(v) {
  if (!isPlainObject(v)) return false;
  const l = /** @type {Record<string, any>} */ (v);
  return Object.keys(l).length === 2 && typeof l.sprint === 'number' && validSprintNumber(l.sprint) && Number.isSafeInteger(l.lesson) && l.lesson >= 1;
}

const RULE_KEYS = ['text', 'sprint', 'lesson', 'repeats', 'commit'];

/** What a rules file holds wrong, or null: `{rules: [...]}`, each rule exactly its five fields and none twice for one lesson. Kept in step with the check `sprint promote` makes before it writes. @param {unknown} rec */
function rulesProblem(rec) {
  if (!isPlainObject(rec) || Object.keys(rec).length !== 1 || !Array.isArray(rec.rules)) return 'is not {rules: [...]}';
  /** @type {Set<string>} */
  const seen = new Set();
  for (const [i, r] of rec.rules.entries()) {
    const at = `rule ${i + 1}`;
    if (!isPlainObject(r) || Object.keys(r).length !== RULE_KEYS.length || !RULE_KEYS.every((k) => k in r)) return `${at} is not an object of exactly ${RULE_KEYS.join(', ')}`;
    if (typeof r.text !== 'string' || r.text.trim() === '') return `${at} holds no text`;
    if (typeof r.sprint !== 'number' || !validSprintNumber(r.sprint) || !Number.isSafeInteger(r.lesson) || r.lesson < 1) return `${at} names no sprint and position`;
    if (!validLink(r.repeats)) return `${at} holds no link to the lesson it repeats`;
    if (typeof r.commit !== 'string' || !/^[0-9a-f]{40,64}$/.test(r.commit)) return `${at} holds no full commit ID`;
    const lesson = `${r.sprint}/${r.lesson}`;
    if (seen.has(lesson)) return `${at} is a second rule for sprint ${r.sprint} lesson ${r.lesson}`;
    seen.add(lesson);
  }
  return null;
}

/**
 * The standing rules, read and checked: none yet when the file isn't there. A link, a folder or a file that doesn't read valid is refused naming it, so a story is never briefed as if no rule stood.
 * @param {string} agile @returns {{ok: true, rules: Record<string, any>[]} | {ok: false, reason: string, detail: string}}
 */
export function readRules(agile) {
  const file = rulesFile(agile);
  let st;
  try { st = lstatSync(file); } catch (e) {
    return /** @type {any} */ (e)?.code === 'ENOENT' ? { ok: true, rules: [] } : no(`${file} can't be read: ${/** @type {any} */ (e)?.message}`, 'invalid-record');
  }
  if (!st.isFile()) return no(`${file} is a link or folder, not a record`, 'invalid-record');
  let rec;
  try { rec = JSON.parse(readFileSync(file, 'utf8')); } catch (e) { return no(`${file} isn't JSON: ${/** @type {any} */ (e)?.message}`, 'invalid-record'); }
  const bad = rulesProblem(rec);
  return bad ? no(`${file} ${bad}`, 'invalid-record') : { ok: true, rules: rec.rules };
}

/** What `evidenceLines` reads of a stored Evidence, so a damaged copy is refused and never thrown on. @param {Record<string, any>} e @returns {string|null} */
function evidenceProblem(e) {
  if (typeof e.outcome !== 'string') return 'lacks its review outcome';
  if (!isTally(e.sprint_findings)) return 'lacks the sprint findings count';
  if (!Array.isArray(e.unreadable) || !e.unreadable.every((u) => isPlainObject(u) && typeof u.path === 'string')) return 'lacks its unreadable list';
  const run = e.run_record;
  if (!isPlainObject(run) || typeof run.present !== 'boolean' || !isPlainObject(run.roles) || !Object.values(run.roles).every((x) => isPlainObject(x))) return 'lacks its run record figures';
  const sb = e.sent_back;
  if (sb !== null && (!isPlainObject(sb) || !Array.isArray(sb.went_back) || !Array.isArray(sb.held))) return 'lacks its sent-back stories';
  for (const s of e.stories) {
    if (!isPlainObject(s) || !isPlainObject(s.findings) || !isTally(s.findings.own) || !isTally(s.findings.other_sprints)) return 'has a story without its findings count';
    if (!isPlainObject(s.acceptance) || !Array.isArray(s.acceptance.lines) || !s.acceptance.lines.every((l) => isPlainObject(l)) || typeof s.acceptance.result_text !== 'string') return 'has a story without its acceptance results';
  }
  return null;
}

/** What is wrong with a stored retrospective of sprint `n`, or null. @param {unknown} rec @param {number} n */
function retroProblem(rec, n) {
  if (!isPlainObject(rec)) return 'is not a JSON object';
  const r = /** @type {Record<string, any>} */ (rec);
  const fields = ['sprint', 'evidence', 'went_well', 'do_better', 'change_next'];
  for (const k of Object.keys(r)) if (!fields.includes(k)) return `has a field it shouldn't: ${k}`;
  for (const k of fields) if (!(k in r)) return `lacks the field ${k}`;
  if (r.sprint !== n) return `says its sprint is ${JSON.stringify(r.sprint)}, not ${n}`;
  if (!isPlainObject(r.evidence) || r.evidence.sprint !== n || !Array.isArray(r.evidence.stories)) return 'holds no Evidence of this sprint';
  const shaped = evidenceProblem(r.evidence);
  if (shaped) return `holds Evidence that ${shaped}`;
  if (!texts(r.went_well)) return 'field went_well must be a list of text';
  if (!texts(r.do_better)) return 'field do_better must be a list of text';
  const entry = (/** @type {any} */ e) => isPlainObject(e) && Object.keys(e).every((k) => ['line', 'item', 'repeats'].includes(k)) && typeof e.line === 'string' && e.line.trim() !== '' && validItemId(e.item)
    && (!('repeats' in e) || validLink(e.repeats));
  if (!Array.isArray(r.change_next) || !r.change_next.every(entry)) return 'field change_next must be a list of {line, item}, a line of text and the item ID made from it, and at most the repeats link';
  return null;
}

/**
 * The stored retrospective of sprint `n`, read back and validated, or the refusal: `no-record` when there is no file, and `invalid-record` naming the file when what is there isn't a retrospective of this sprint.
 * @param {string} agile @param {number} n @returns {{ok: true, record: Record<string, any>} | Refused}
 */
export function readStored(agile, n) {
  const file = sprintRetroFile(agile, n);
  let st;
  try { st = lstatSync(file); } catch (e) {
    return /** @type {any} */ (e)?.code === 'ENOENT' ? no(`${file} is not there`, 'no-record') : no(`${file} can't be read: ${/** @type {any} */ (e)?.message}`, 'invalid-record');
  }
  if (!st.isFile()) return no(`${file} is a link or folder, not a record`, 'invalid-record');
  let rec;
  try { rec = JSON.parse(readFileSync(file, 'utf8')); } catch (e) { return no(`${file} isn't JSON: ${/** @type {any} */ (e)?.message}`, 'invalid-record'); }
  const bad = retroProblem(rec, n);
  return bad ? no(`${file} ${bad}`, 'invalid-record') : { ok: true, record: rec };
}

/** @param {number} n a count @param {string} one @param {string} many */
const plural = (n, one, many) => `${n} ${n === 1 ? one : many}`;

/** @param {Record<string, number>} c */
const countsLine = (c) => MARKS.map((m) => `${c[m]} ${m}`).join(', ');

/** The Evidence as lines for people. @param {Record<string, any>} e @returns {string[]} */
function evidenceLines(e) {
  const out = [`Sprint ${e.sprint}, review outcome: ${e.outcome === '' ? 'none recorded' : e.outcome}.`];
  for (const s of e.stories) {
    const marks = [s.no_commit ? 'no commit' : '', s.held === '' ? '' : `held: ${s.held}`].filter((m) => m !== '');
    const commits = s.commits === null ? `commits unread (${s.commits_unread})` : plural(s.commits, 'commit', 'commits');
    const other = Object.values(s.findings.other_sprints).some((n) => n !== 0) ? `; filed for another sprint: ${countsLine(s.findings.other_sprints)}` : '';
    out.push(`- ${s.id} (${s.status})${marks.length ? `, ${marks.join(', ')}` : ''}: ${commits}; findings ${countsLine(s.findings.own)}${other}`);
    for (const l of s.acceptance.lines) out.push(`  - ${l.ruling === '' ? 'no ruling' : l.ruling}: ${l.line}${l.showed === '' ? '' : ` - ${l.showed}`}`);
    if (s.acceptance.result_text !== '') out.push(`  - result, not paired with the lines: ${s.acceptance.result_text}`);
  }
  out.push(`Sprint findings: ${countsLine(e.sprint_findings)}.`);
  if (e.sent_back) out.push(`Sent back: ${e.sent_back.went_back.join(', ') || 'no story'} went back; held: ${e.sent_back.held.join(', ') || 'none'}.`);
  for (const u of e.unreadable) out.push(`Unreadable${u.story === '' ? '' : ` (${u.story})`}: ${u.path} - ${u.detail}`);
  const run = e.run_record;
  if (!run.present) out.push('Run record: absent, so there are no dispatch figures for this sprint.');
  else {
    const rows = Object.entries(run.roles).map(([role, r]) => `${role}: ${plural(r.dispatches, 'dispatch', 'dispatches')}${r.tokens === undefined ? '' : `, ${r.tokens} tokens`}${r.unrecorded ? `, ${r.unrecorded} returned no token figure` : ''}`);
    out.push(`Run record: ${rows.length ? rows.join('; ') : 'no dispatch for this sprint'}.`);
    for (const [flag, said] of [['capped', 'at its size bound'], ['rotated', 'rotated, so older events are gone'], ['cut', 'cut by a cycle boundary, so earlier dispatches are not counted']]) {
      if (run[flag]) out.push(`The run record is ${said}, so the figures may fall short.`);
    }
  }
  return out;
}

/** A stored retrospective for people: Evidence, What went well, What could we do better and Change next, each Change next line beside the ID of its item (D-07). @param {Record<string, any>} r */
export function renderRetro(r) {
  const list = (/** @type {string[]} */ items) => (items.length ? items.map((i) => `- ${i}`) : ['- nothing']);
  return [`# Retrospective, sprint ${r.sprint}`, '', '## Evidence', ...evidenceLines(r.evidence), '', '## What went well', ...list(r.went_well), '',
    '## What could we do better', ...list(r.do_better), '', '## Change next', ...list(r.change_next.map((/** @type {{line: string, item: string, repeats?: {sprint: number, lesson: number}}} */ c) => `${c.line} (${c.item})${c.repeats ? `, repeats sprint ${c.repeats.sprint} lesson ${c.repeats.lesson}` : ''}`)), ''].join('\n');
}

/**
 * A sprint's retrospective, read-only: written, the stored record and its text; else the Evidence a write would store now. A file that isn't a retrospective of this sprint is refused naming it,
 * never answered as no file, since the workflow writes only on `written: false`.
 * @param {string} agile @param {string} id @param {Reads} reads
 */
export function sprintRetro(agile, id, reads) {
  return underAgileLock(agile, () => {
    const had = readSprint(agile, id);
    if (had.ok === false) return had;
    const stored = readStored(agile, had.record.number);
    if (stored.ok === true) return { ok: /** @type {const} */ (true), written: /** @type {const} */ (true), record: stored.record, text: renderRetro(stored.record) };
    if (stored.reason !== 'no-record') return stored;
    const got = retroEvidence(agile, id, reads);
    return got.ok === false ? got : { ok: /** @type {const} */ (true), written: /** @type {const} */ (false), evidence: got.evidence };
  });
}

/**
 * The lessons of every other sprint's retrospective, read-only (D-14): each Change next line of a stored `retro.json`, as its sprint, its position there counted from 1 and its line. Only the stored copy is read (D-10).
 * A sprint with no retrospective holds no lesson, and one whose `retro.json` doesn't read as a retrospective is listed as unreadable, never as a sprint with no lessons.
 * @param {string} agile @param {string} id the sprint whose retrospective is being written, which is left out
 */
export function sprintLessons(agile, id) {
  return underAgileLock(agile, () => {
    const had = readSprint(agile, id);
    if (had.ok === false) return had;
    /** @type {{sprint: number, lesson: number, line: string}[]} */
    const lessons = [];
    /** @type {{sprint: number, detail: string}[]} */
    const unreadable = [];
    for (const n of sprintNumbers(agile)) {
      if (n === had.record.number) continue;
      const stored = readStored(agile, n);
      if (stored.ok === false) { if (stored.reason !== 'no-record') unreadable.push({ sprint: n, detail: stored.detail }); continue; }
      for (const [i, c] of stored.record.change_next.entries()) lessons.push({ sprint: n, lesson: i + 1, line: c.line });
    }
    return { ok: /** @type {const} */ (true), lessons, unreadable };
  });
}
