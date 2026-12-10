// @ts-check
// agile-review.mjs - what a sprint's review shows (D-16): the sprint's "done when" lines as its file holds them, and each story with what it delivers, its acceptance lines with
// what each check showed, and its held and no-commit marks; it writes nothing
// every record is read through agile-records.mjs under the agile lock, as the wave's read is, so a half-finished write is finished first
// the findings (D-17) come from each story's records folder and the sprint's own: what a review raised, and each finding marked fixed, survived, refuted or deferred
// nothing is imported from planning/core.mjs, which reads its own argv when loaded, so the folder is read here the way its `readQueue` reads one
'use strict';

import { closeSync, constants, fstatSync, lstatSync, openSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { RULINGS, deriveCounts, fixFileIssue, recordName } from './adjudication-record.mjs';
import { usableFixCommit } from './filing-decision.mjs';
import { isQueueName, queueIdentity } from './deferred-queue.mjs';
import { sprintFile, storyRecord, storyRecordsDir } from './agile-paths.mjs';
import { readSprint, readStory, underAgileLock } from './agile-records.mjs';
import { isPlainObject } from './text-util.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */
/** @typedef {{line: string, ruling: string, showed: string}} Line */

/** The acceptance line as `recordStoryResult` writes it into the result: each run of whitespace one space, the ends trimmed. @param {string} s */
const flat = (s) => s.replace(/\s+/g, ' ').trim();

/**
 * A story's acceptance lines with each ruling and what its check showed, read from the result `recordStoryResult` wrote: one numbered line for each acceptance line,
 * in the record's order, `<n>. <ruling>: <flattened line> - <what the check showed>`. A line is matched by its flattened text and never split on the dash, since a line
 * can hold one. Without a result the lines carry no ruling. A result that doesn't pair line for line is answered whole as text with the lines unpaired, never guessed at.
 * @param {string[]} acceptance @param {string} result
 * @returns {{lines: Line[], paired: boolean, result_text: string}}
 */
export function checks(acceptance, result) {
  const bare = acceptance.map((line) => ({ line, ruling: '', showed: '' }));
  if (result === '') return { lines: bare, paired: false, result_text: '' };
  const written = result.split('\n');
  /** @type {Line[]} */
  const lines = [];
  if (written.length === acceptance.length) {
    for (const [i, line] of acceptance.entries()) {
      const ruling = ['pass', 'fail'].find((r) => written[i].startsWith(`${i + 1}. ${r}: ${flat(line)} - `));
      if (ruling === undefined) break;
      const showed = written[i].slice(`${i + 1}. ${ruling}: ${flat(line)} - `.length);
      if (showed === '') break;
      lines.push({ line, ruling, showed });
    }
  }
  return lines.length === acceptance.length && acceptance.length > 0 ? { lines, paired: true, result_text: '' } : { lines: bare, paired: false, result_text: result };
}

/** @typedef {{path: string, detail: string}} Unreadable */

/**
 * One finding as a review shows it, marked `refuted`, `fixed`, `survived` or `deferred`. A downgraded ruling and an override ride beside `survived`, and a finding
 * the user overrode is never `fixed`, whatever else its entry carries.
 * @param {Record<string, any>} e an adjudication record's entry
 */
function ruledFinding(e) {
  const overridden = e.overridden === true;
  // the same test the filing decision reads a stored entry by: a blank or malformed fix is no fix, so a blocker that stood never reads as fixed
  const commit = usableFixCommit(e.fix_commit);
  const file = e.fix_file !== undefined && fixFileIssue(e.fix_file) === '';
  const fixed = e.ruling === 'survived' && !overridden && (commit || file);
  const mark = e.ruling === 'refuted' ? 'refuted' : fixed ? 'fixed' : 'survived';
  return { file: e.file, line: e.line, severity: e.severity, claim: e.claim, mark, downgraded: e.ruling === 'downgraded', overridden,
    fix_commit: fixed && commit ? e.fix_commit : '', fix_file: fixed && file ? e.fix_file : '' };
}

/** A finding a gate deferred: raised, with no ruling yet. @param {Record<string, any>} f */
const queuedFinding = (f) => ({ file: f.file, line: f.line, severity: f.severity, claim: f.claim, mark: 'deferred', downgraded: false, overridden: false, fix_commit: '', fix_file: '' });

/** A finding an advisory reviewer raised: no ruling exists, so its mark is none of the four a ruled or queued finding takes. @param {Record<string, any>} f */
const raisedFinding = (f) => ({ file: f.file, line: f.line, severity: f.severity, claim: f.claim, mark: 'raised', downgraded: false, overridden: false, fix_commit: '', fix_file: '' });

/** The trigger, discriminator and round a findings file's name spells, as `reviewFileName` builds it; a name with no discriminator (`REVIEW-plan.md`) has ''. @param {string} stem the name without `REVIEW-` and `.md` */
function reviewIdentity(stem) {
  const again = /^(.*)-r(\d+)$/.exec(stem);
  const [rest, round] = again && Number(again[2]) > 1 ? [again[1], Number(again[2])] : [stem, 1];
  const dash = rest.indexOf('-');
  return dash < 0 ? { trigger: rest, discriminator: '', round } : { trigger: rest.slice(0, dash), discriminator: rest.slice(dash + 1), round };
}

/** What a Markdown review with no record beside it is: `review-file` writes it before triage, so a fire that stopped there left no outcome. */
const NO_OUTCOME = 'a review that ran and has no recorded outcome: no ADJUDICATION or DEFERRED record sits beside it';

/** The range a fire covered, by the commit ids it resolved to and else the spellings it was called with. @param {Record<string, any>} r */
const rangeOf = (r) => ({ base: String(r.base_id ?? r.base ?? ''), head: String(r.head_id ?? r.head ?? '') });

/** The sprint a record names, as it spells it, so a review marks the fires another sprint's story passed through. @param {unknown} phase */
const sprintOf = (phase) => (typeof phase === 'string' ? phase : '');

/**
 * Every fire one records folder holds, each with its phase (the sprint it names), its trigger, discriminator, round, range, the count raised and its findings. A fire with an adjudication record is
 * listed from the record, and a queue member with no record beside it as deferred. A folder that is a link or doesn't read, a file that isn't a plain one, one that
 * doesn't parse and one whose own fields don't spell its name are listed as unreadable, never as no findings. A folder that isn't there holds no fire.
 * An advisory fire writes no record, so it is listed from the findings file its reviewer left, a `REVIEW-` file with neither a record nor a queue member of its name beside it: its findings
 * are marked `raised` and carry no ruling, and one that doesn't hold the reviewer's object is unreadable. In a story's folder only a record or member of the sprint under review
 * pairs with it: another sprint's of the same name leaves the file listed as raised, unless it isn't JSON, which is that other sprint's adjudicated Markdown review.
 * A Markdown review with nothing beside it is a fire that stopped before its outcome was recorded, and it is listed as unreadable with a detail that says so.
 * @param {string} agile @param {string} home a story's or the sprint's records folder @param {boolean} storyHome whether `home` is a story's, shared by every sprint it passes through
 * @param {string} sprintKey the sprint under review, spelled as a record's `phase` spells it
 * @returns {{fires: Record<string, any>[], unreadable: Unreadable[]}}
 */
function readFires(agile, home, storyHome, sprintKey) {
  const at = (/** @type {string} */ file) => relative(dirname(agile), file);
  /** @type {Record<string, any>[]} */
  const fires = [];
  /** @type {Unreadable[]} */
  const unreadable = [];
  const why = (/** @type {unknown} */ e) => (e instanceof Error ? e.message : String(e));
  let stat;
  try { stat = lstatSync(home); } catch (e) {
    if (e instanceof Error && /** @type {any} */ (e).code === 'ENOENT') return { fires, unreadable };
    return { fires, unreadable: [{ path: at(home), detail: why(e) }] };
  }
  if (!stat.isDirectory()) return { fires, unreadable: [{ path: at(home), detail: 'a link or a file where a records folder should be - not read' }] };
  /** @type {string[]} */
  let names;
  try { names = readdirSync(home).sort((a, b) => a.localeCompare(b)); } catch (e) { return { fires, unreadable: [{ path: at(home), detail: why(e) }] }; }
  /** @param {string} name @returns {string | null} the file's text, or null once it is listed as unreadable (a link, a FIFO or a folder is never read) */
  const read = (name) => {
    const file = join(home, name);
    const notPlain = 'not a regular file - a link wearing a record\'s name is not a record';
    /** @type {number | undefined} */
    let fd;
    try {
      // the name is refused first because Node leaves O_NOFOLLOW undefined on Windows, where the open alone would follow a link
      const named = lstatSync(file);
      if (named.isSymbolicLink() || !named.isFile()) throw new Error(notPlain);
      // opened once, so what is checked is what is read: a file swapped for a FIFO after a name check can't block the run under the lock
      fd = openSync(file, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
      // dev and ino tie the open to the name checked above, so a swap in between is refused where O_NOFOLLOW is no help
      const opened = fstatSync(fd);
      if (!opened.isFile() || opened.dev !== named.dev || opened.ino !== named.ino) throw new Error(notPlain);
      return readFileSync(fd, 'utf8');
    } catch (e) {
      unreadable.push({ path: at(file), detail: e instanceof Error && /** @type {any} */ (e).code === 'ELOOP' ? notPlain : why(e) });
      return null;
    } finally {
      if (fd !== undefined) closeSync(fd);
    }
  };
  /** @param {string} name @returns {{ok: true, value: any} | null} null once the file is listed as unreadable */
  const parse = (name) => {
    const text = read(name);
    if (text === null) return null;
    try { return { ok: true, value: JSON.parse(text) }; } catch (e) {
      unreadable.push({ path: at(join(home, name)), detail: why(e) });
      return null;
    }
  };
  // the record names that were read as a fire, each with the phase it names: only a regular file that reads supersedes a queue member, as `readQueue` has it
  const filed = new Map();
  // the same for each queue member that read, a superseded one included, so its phase still tells whose it was
  const queued = new Map();
  for (const name of names) {
    if (!name.endsWith('.json') || isQueueName(name)) continue;
    const got = parse(name);
    if (!got) continue;
    const r = got.value;
    const spelled = isPlainObject(r) && typeof r.trigger === 'string' && typeof r.discriminator === 'string' && Number.isSafeInteger(r.round) ? recordName(r.trigger, r.discriminator, r.round) : '';
    if (spelled !== name || !Array.isArray(r.entries) || !r.entries.every((e) => isPlainObject(e) && RULINGS.includes(e.ruling))) {
      unreadable.push({ path: at(join(home, name)), detail: spelled === '' ? 'not a review record' : spelled === name ? 'the record\'s entries are not a list of ruled findings' : `a record filed as ${name} whose own fields spell ${spelled}` });
      continue;
    }
    filed.set(name, r.phase);
    fires.push({ phase: sprintOf(r.phase), trigger: r.trigger, discriminator: r.discriminator, round: r.round, range: rangeOf(r), raised: deriveCounts(r.entries).raised, source: 'record', findings: r.entries.map(ruledFinding) });
  }
  for (const name of names) {
    if (!isQueueName(name)) continue;
    const got = parse(name);
    if (!got) continue;
    const id = queueIdentity(name, got.value);
    if (!id.ok) { unreadable.push({ path: at(join(home, name)), detail: id.detail }); continue; }
    const record = recordName(id.trigger, id.discriminator, id.round);
    queued.set(name, id.phase);
    // a story's folder is shared by every sprint it passes through, so only its own sprint's ruling clears the member
    if (filed.has(record) && (!storyHome || filed.get(record) === id.phase)) continue;
    fires.push({ phase: sprintOf(id.phase), trigger: id.trigger, discriminator: id.discriminator, round: id.round, range: rangeOf(got.value), raised: deriveCounts(got.value.findings).raised, source: 'queue', findings: got.value.findings.map(queuedFinding) });
  }
  // an advisory reviewer's findings file: a fire of its own only when no record or member of its name sits beside it
  for (const name of names) {
    if (!name.startsWith('REVIEW-') || !name.endsWith('.md') || name.length <= 'REVIEW-.md'.length) continue;
    const stem = name.slice('REVIEW-'.length, -'.md'.length);
    const beside = [`ADJUDICATION-${stem}.json`, `DEFERRED-${stem}.json`].filter((n) => names.includes(n));
    // a file that didn't read names no sprint and still pairs, as before; one that read pairs only when it is this sprint's
    const phaseOf = (/** @type {string} */ n) => (filed.has(n) ? filed.get(n) : queued.get(n));
    if (beside.some((n) => !storyHome || phaseOf(n) === undefined || phaseOf(n) === sprintKey)) continue;
    const text = read(name);
    if (text === null) continue;
    /** @type {any} */
    let r;
    try { r = JSON.parse(text); } catch (e) {
      // another sprint's record of the stem: a Markdown review that read cleanly is that sprint's adjudicated one, and only a findings object is this sprint's advisory file
      if (beside.length === 0) unreadable.push({ path: at(join(home, name)), detail: text.startsWith('# Review ') ? NO_OUTCOME : why(e) });
      continue;
    }
    if (!isPlainObject(r) || !Array.isArray(r.findings) || !r.findings.every(isPlainObject)) {
      unreadable.push({ path: at(join(home, name)), detail: 'not the findings object a reviewer returns' });
      continue;
    }
    fires.push({ phase: '', ...reviewIdentity(stem), range: { base: '', head: '' }, raised: r.findings.length, source: 'advisory', findings: r.findings.map(raisedFinding) });
  }
  return { fires, unreadable };
}

/**
 * Everything the review of one sprint shows, for a sprint in any state: its number, status and outcome, its `done_when` entries exactly as its file holds them (D-08), and one
 * entry for each story in the sprint's order. `not_done` names the stories that aren't done, so a workflow never works that out itself. Each story carries its review fires,
 * `sprint_fires` the sprint's own, and `unreadable` names what couldn't be read, each with its story ('' for the sprint's own folder).
 * Takes no lock: the caller holds the agile one (`sprintReview` does, and so does the retrospective's write, which works Evidence out inside its own).
 * @param {string} agile @param {string} sprint a sprint's number as the call spelled it
 */
export function readSprintReview(agile, sprint) {
  const had = readSprint(agile, sprint);
  if (had.ok === false) return had;
  const { number, status, review, done_when, stories: ids } = had.record;
  /** @type {(Unreadable & {story: string})[]} */
  const unreadable = [];
  const stories = [];
  const sprintKey = relative(dirname(agile), sprintFile(agile, number));
  for (const id of ids) {
    const got = readStory(agile, id);
    if (got.ok === false) return got;
    const r = got.record;
    const found = readFires(agile, storyRecordsDir(storyRecord(agile, id)), true, sprintKey);
    unreadable.push(...found.unreadable.map((u) => ({ story: id, ...u })));
    stories.push({ id, delivers: r.delivers, status: r.status, held: r.held, no_commit: r.no_commit, acceptance: checks(r.acceptance, r.result), fires: found.fires });
  }
  const own = readFires(agile, storyRecordsDir(sprintFile(agile, number)), false, sprintKey);
  unreadable.push(...own.unreadable.map((u) => ({ story: '', ...u })));
  return { ok: /** @type {const} */ (true), sprint: number, status, review, done_when, stories, not_done: stories.filter((s) => s.status !== 'done').map((s) => s.id), sprint_fires: own.fires, unreadable };
}

/** The review of one sprint under the agile lock. @param {string} agile @param {string} sprint a sprint's number as the call spelled it */
export function sprintReview(agile, sprint) {
  return underAgileLock(agile, () => readSprintReview(agile, sprint));
}
