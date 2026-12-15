// @ts-check
// agile-review.mjs - what a sprint's review shows (D-16): the sprint's "done when" lines as its file holds them, and each story with what it delivers, its acceptance lines with
// what each check showed, and its held and no-commit marks; it writes nothing
// every record is read through agile-records.mjs under the agile lock, as the wave's read is, so a half-finished write is finished first
'use strict';

import { closeSync, constants, fstatSync, lstatSync, openSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { RULINGS, deriveCounts, fixFileIssue, recordName } from './adjudication-record.mjs';
import { usableFixCommit } from './filing-decision.mjs';
import { openReview } from './review-file.mjs';
import { readBranch, mergeBaseOf, releaseLayers } from './agile-git.mjs';
import { answeredReleaseBranch } from './agile-setup.mjs';
import { mergeLayers } from './config-merge.mjs';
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
 * One finding as a review shows it, marked `refuted`, `fixed` or `survived`. A downgraded ruling and an override ride beside `survived`, and a finding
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

/** @param {Record<string, any>} f */
const raisedFinding = (f) => ({ file: f.file, line: f.line, severity: f.severity, claim: f.claim, mark: 'raised', downgraded: false, overridden: false, fix_commit: '', fix_file: '' });

/** The trigger, discriminator and round a findings file's name spells, as `reviewFileName` builds it; a name with no discriminator (`REVIEW-plan.md`) has ''. @param {string} stem the name without `REVIEW-` and `.md` */
function reviewIdentity(stem) {
  const again = /^(.*)-r(\d+)$/.exec(stem);
  const [rest, round] = again && Number(again[2]) > 1 ? [again[1], Number(again[2])] : [stem, 1];
  const dash = rest.indexOf('-');
  return dash < 0 ? { trigger: rest, discriminator: '', round } : { trigger: rest.slice(0, dash), discriminator: rest.slice(dash + 1), round };
}

/** What a Markdown review with no record beside it is: `review-file` writes it before triage, so a fire that stopped there left no outcome. */
const NO_OUTCOME = 'a review that ran and has no recorded outcome: no ADJUDICATION record sits beside it';

/** The range a fire covered, by the commit ids it resolved to and else the spellings it was called with. @param {Record<string, any>} r */
const rangeOf = (r) => ({ base: String(r.base_id ?? r.base ?? ''), head: String(r.head_id ?? r.head ?? '') });

/** The sprint a record names, as it spells it, so a review marks the fires another sprint's story passed through. @param {unknown} phase */
const sprintOf = (phase) => (typeof phase === 'string' ? phase : '');

/**
 * A story folder is shared by all its sprints, so only the same sprint’s record supersedes an advisory review.
 * @param {string} agile @param {string} home a story's or the sprint's records folder @param {boolean} storyHome whether `home` is a story's, shared by every sprint it passes through
 * @param {string} sprintKey the sprint under review, spelled as a record's `phase` spells it
 * @returns {{fires: Record<string, any>[], unreadable: Unreadable[]}}
 */
function readFires(agile, home, storyHome, sprintKey, branch = '', ranges = new Map()) {
  const at = (/** @type {string} */ file) => relative(dirname(agile), file);
  /** @type {Record<string, any>[]} */
  const fires = [];
  /** @type {Unreadable[]} */
  const unreadable = [];
  const why = (/** @type {unknown} */ e) => (e instanceof Error ? e.message : String(e));
  const times = new Map();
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
      times.set(name, opened.mtimeMs);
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
  const filed = new Map();
  for (const name of names) {
    if (!name.endsWith('.json') || name.startsWith('DEFERRED-')) continue;
    const got = parse(name);
    if (!got) continue;
    const r = got.value;
    const spelled = isPlainObject(r) && typeof r.trigger === 'string' && typeof r.discriminator === 'string' && Number.isSafeInteger(r.round) ? recordName(r.trigger, r.discriminator, r.round) : '';
    if (spelled !== name || !Array.isArray(r.entries) || !r.entries.every((e) => isPlainObject(e) && RULINGS.includes(e.ruling))) {
      unreadable.push({ path: at(join(home, name)), detail: spelled === '' ? 'not a review record' : spelled === name ? 'the record\'s entries are not a list of ruled findings' : `a record filed as ${name} whose own fields spell ${spelled}` });
      continue;
    }
    filed.set(name, r.phase);
    fires.push({ ...(r.repo ? { repo: r.repo } : {}), phase: sprintOf(r.phase), trigger: r.trigger, discriminator: r.discriminator, round: r.round, range: rangeOf(r), raised: deriveCounts(r.entries).raised, source: 'record', findings: r.entries.map(ruledFinding) });
  }
  for (const name of names) {
    if (!name.startsWith('REVIEW-') || !name.endsWith('.md') || name.length <= 'REVIEW-.md'.length) continue;
    const stem = name.slice('REVIEW-'.length, -'.md'.length);
    const beside = `ADJUDICATION-${stem}.json`;
    if (names.includes(beside) && (!storyHome || !filed.has(beside) || filed.get(beside) === sprintKey)) continue;
    const text = read(name);
    if (text === null) continue;
    /** @type {any} */
    let r;
    const id = reviewIdentity(stem);
    const ends = !storyHome && id.trigger === 'diff' && /^([a-f0-9]{7,40})-([a-f0-9]{7,40})$/i.exec(id.discriminator);
    try { r = JSON.parse(text); } catch (e) {
      if (names.includes(beside)) continue;
      r = ends && openReview(text, stem);
      if (!r) {
        unreadable.push({ path: at(join(home, name)), detail: text.startsWith('# Review ') ? NO_OUTCOME : why(e) });
        continue;
      }
    }
    if (!isPlainObject(r) || !Array.isArray(r.findings) || !r.findings.every(isPlainObject)) {
      unreadable.push({ path: at(join(home, name)), detail: 'not the findings object a reviewer returns' });
      continue;
    }
    const open = ends && r.gate !== 'advisory' && r.open !== false;
    const range = ends ? rangeOf({ base: ends[1], head: ends[2], ...r }) : rangeOf(r);
    const findings = r.findings.map((f) => ({ ...raisedFinding(f), mark: open ? (f.refuted ? 'refuted' : 'open') : 'raised' }));
    fires.push({ phase: ends ? sprintKey : '', ...id, ...(r.repo ? { repo: r.repo } : {}), range,
      raised: r.raised ?? findings.length, source: open ? 'open' : 'advisory', findings });
  }
  if (!storyHome) markReplaced(agile, branch, ranges, fires, times);
  return { fires, unreadable };
}

// A branch tip outranks file timestamps, which a fresh checkout can change.
function markReplaced(agile, branch, ranges, fires, times) {
  const diffs = fires.filter((f) => f.trigger === 'diff' && f.range.base && f.range.head);
  if (branch && diffs.some((f) => !f.repo)) {
    const root = dirname(dirname(agile));
    const tip = readBranch(root, branch);
    if (tip.ok && tip.sha) {
      const { layers, warnings } = mergeLayers(join(dirname(agile), 'config.json'));
      const name = answeredReleaseBranch({ layers: releaseLayers(root, warnings.length ? {} : layers) });
      const release = name && readBranch(root, name);
      const base = release && release.ok && release.sha && mergeBaseOf(root, release.sha, tip.sha);
      ranges.set('', { head: tip.sha, base: base && base.ok ? base.sha : '' });
    }
  }
  const newest = new Map();
  for (const fire of diffs) {
    const repo = fire.repo || '';
    const range = ranges.get(repo);
    const current = range && range.head.startsWith(fire.range.head) && (!range.base || range.base.startsWith(fire.range.base));
    const stem = `${fire.trigger}-${fire.discriminator}`;
    const modified = times.get(fire.source === 'record' ? `ADJUDICATION-${stem}.json` : `REVIEW-${stem}.md`);
    const prev = newest.get(repo);
    if (!prev || (current && !prev.current) || (current === prev.current && modified > prev.modified)) {
      newest.set(repo, { current, fire, modified });
    }
  }
  for (const fire of diffs) {
    if (newest.get(fire.repo || '').fire === fire) continue;
    fire.replaced = true;
    for (const finding of fire.findings) finding.mark = 'replaced';
  }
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
  const ranges = new Map();
  const sprintKey = relative(dirname(agile), sprintFile(agile, number));
  for (const id of ids) {
    const got = readStory(agile, id);
    if (got.ok === false) return got;
    const r = got.record;
    for (const range of r.range) {
      if (range.repo && range.last) ranges.set(range.repo, { head: range.last, base: '' });
    }
    const found = readFires(agile, storyRecordsDir(storyRecord(agile, id)), true, sprintKey);
    unreadable.push(...found.unreadable.map((u) => ({ story: id, ...u })));
    stories.push({ id, delivers: r.delivers, status: r.status, held: r.held, no_commit: r.no_commit, acceptance: checks(r.acceptance, r.result), fires: found.fires });
  }
  const own = readFires(agile, storyRecordsDir(sprintFile(agile, number)), false, sprintKey, had.record.branch, ranges);
  unreadable.push(...own.unreadable.map((u) => ({ story: '', ...u })));
  return { ok: /** @type {const} */ (true), sprint: number, status, review, done_when, stories, not_done: stories.filter((s) => s.status !== 'done').map((s) => s.id), sprint_fires: own.fires, unreadable };
}

/** The review of one sprint under the agile lock. @param {string} agile @param {string} sprint a sprint's number as the call spelled it */
export function sprintReview(agile, sprint) {
  return underAgileLock(agile, () => readSprintReview(agile, sprint));
}
