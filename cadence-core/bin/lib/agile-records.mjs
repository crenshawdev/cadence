// @ts-check
// agile-records.mjs - reads, validates and writes the agile path's epic, sprint and story records (D-13), and nothing else does
// every read validates, since no hook stops a hand edit; a refusal is a value naming the file and the problem, never a throw
// every write takes the agile folder's one lock, reads what it depends on inside it, and goes through the planning store
'use strict';

import { createHash, randomBytes } from 'node:crypto';
import { lstatSync, readFileSync, readdirSync, realpathSync } from 'node:fs';
import { basename, dirname, join, relative, resolve, sep } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import {
  addItem, appendEntry, backlogProblem, captureItem, combineBacklogs, cutEntry, decisionsProblem, fillItems, moveEntry, prependEntry, readBacklog, removeEntries, requirementsProblem, writeBacklog,
} from './agile-backlog.mjs';
import {
  agileLockFile, backlogFile, epicFile, gitJournalFile, gitTreeWithoutJournal, isRecordPath, landingFile, landingOutFile, oldCaptureFile, pendingFile, sprintFile, sprintNumberOfDir, sprintRetroFile, sprintsDir, storiesDir, storyId, storyIdNumber, storyIdOfFile,
  storyRecord, validEpicId, validItemId, validSprintNumber, validStoryId,
} from './agile-paths.mjs';
import { CAPTURE_HEADINGS } from './capture-file.mjs';
import { isBranchName } from './config-value.mjs';
import { intersects } from './lease-grammar.mjs';
import { planPaths } from './plan-brief.mjs';
import { normalize, parseCaptureSnippets, sectionSpan } from './planning-files.mjs';
import { atomicWrite, makeDir, removeTree, unlinkFile, withPlanningFileLock } from './planning-store.mjs';
import { byCodeUnit } from './text-util.mjs';

/** @typedef {Record<string, any>} AgileRecord */
/** @typedef {{ok: false, reason: string, detail: string, hint?: string, files?: string[]}} Refused */

export const STORY_STATUSES = Object.freeze(['backlog', 'ready', 'in-progress', 'review', 'done']);
export const EPIC_STATUSES = Object.freeze(['open', 'done']);
export const SPRINT_STATUSES = Object.freeze(['planned', 'building', 'in-review', 'closed']);
/** A sprint's review outcome: empty until the user's acceptance or send-back is recorded. */
export const SPRINT_REVIEWS = Object.freeze(['', 'accepted', 'sent-back']);

/** A field's kind is a name below, or the list of values it may hold. @typedef {string | readonly string[]} Kind */

/** @type {Record<string, Kind>} */
const STORY_FIELDS = {
  id: 'story-id', delivers: 'text', acceptance: 'texts', files: 'paths', builds_on: 'story-ids', epic: 'epic-or-empty',
  size: 'size', item: 'item-or-empty', plan: 'text', result: 'text', status: STORY_STATUSES, range: 'commit-ranges', no_commit: 'flag', held: 'text', went_back: 'went-back',
  requirements: 'requirement-ids', planned: 'flag',
};

/**
 * The commits a story built, as a list of ranges (D-25): one `{first, last}` for each unbroken stretch of them, in the order recorded. `first` is the
 * commit a stretch started from, which is not part of the story, and `last` is its last commit. Each range is read as the story's own commits, the
 * first-parent line from `last` back to `first` less any merge commit on it, never as everything `git rev-list first..last` reaches. Whoever fills a
 * range keeps `first` on `last`'s first-parent line, and the landing refuses one that doesn't. An empty list means no build has recorded one.
 * The list's last range may be open (D-30): a `first` and an empty `last`, a build that has started and not come back. Wherever a range's end is read,
 * an open range counts as absent. The first range is the build's (D-23), and build order reads it alone.
 */
const noRanges = () => [];

/**
 * What a story made new holds of its build: no range, no mark and no hold. The mark says the story's build came back with no commit (D-33). `held` is why the story
 * is held for its sprint's review, empty when it isn't (D-31); `holdStory` or a second failed check sets it, and `unholdStory` empties it. `planned` says the build checked and reviewed the plan the
 * story holds now, so a later run builds it without planning it again; any change to the plan takes it away.
 */
const freshBuild = () => ({ range: noRanges(), no_commit: false, held: '', went_back: [], planned: false });

/** Supply defaults for fields missing from older story records. */
const STORY_FILL = { size: '', item: '', range: Object.freeze(noRanges()), no_commit: false, held: '', went_back: Object.freeze([]), requirements: Object.freeze([]), planned: false };

/** Read a single commit range as a list and leave incomplete pairs for validation. @param {AgileRecord} rec */
function legacyRange(rec) {
  const pair = rec.range;
  if (!plain(pair) || !onlyKeys(pair, ['first', 'last'])) return;
  if (pair.first === '' && pair.last === '') rec.range = noRanges();
  else if (pair.first !== '' && pair.last !== '') rec.range = [pair];
}

/** @type {Record<string, Kind>} */
export const EPIC_FIELDS = {
  id: 'epic-id', name: 'text', outcome: 'text', status: EPIC_STATUSES, requirements: 'requirement-ids', spine_decisions: 'spine-decisions', source: 'text',
};

/** An epic file written before epic intake has none of the design fields, and the read takes them as empty (D-08, D-09). */
const EPIC_FILL = { requirements: [], spine_decisions: [], source: '' };

/** @type {Record<string, Kind>} */
const SPRINT_FIELDS = { number: 'sprint-number', epic: 'epic-or-empty', stories: 'unique-story-ids', status: SPRINT_STATUSES, review: SPRINT_REVIEWS, branch: 'branch-or-empty', done_when: 'done-when' };

/** A sprint file written before the branch field has none, and the read takes it as empty: no branch has been made (D-15). One before `done_when` reads it empty too (D-14). */
const SPRINT_FILL = { branch: '', done_when: [] };

/** The local landing file tracks the sprint, commits and suite result. @type {Record<string, Kind>} */
const LANDING_FIELDS = {
  sprint: 'sprint-number', release_branch: 'branch', landing_branch: 'branch-or-empty', landing_base: 'commit-or-empty', sprint_branch: 'branch', sprint_tip: 'commit',
  going_back: 'story-ids', accepted: 'landing-picks', picked_tip: 'commit-or-empty', passed: 'commit-or-empty',
  failure: ['', 'suite-failed', 'suite-killed'], not_moved: 'nested-commits',
};

/** What a story's content is: the fields a make gives and an edit replaces. The rest are the script's. */
/** A backlog item's fields (D-11): no status, since an item is uncut while the backlog's order lists it. */
const ITEM_FIELDS = {
  id: 'item-id', name: 'text', epic: 'epic-or-empty', done_when: 'texts', outcome: 'text', requirements: 'requirement-ids', spine_decisions: 'spine-decisions',
};

const STORY_CONTENT = ['delivers', 'acceptance', 'files', 'builds_on', 'size', 'plan', 'result', 'requirements', 'planned'];

/** @param {unknown} v */
const plain = (v) => typeof v === 'object' && v !== null && !Array.isArray(v);

/** The object holds exactly these keys, checked directly so no sort runs without a comparator. @param {object} o @param {string[]} keys */
const onlyKeys = (o, keys) => Object.keys(o).length === keys.length && keys.every((k) => Object.hasOwn(o, k));

/** A path a record names is inside the repository: not rooted, no `..` step, no control character. @param {unknown} p */
function repoRelative(p) {
  return typeof p === 'string' && p !== '' && !/^([/\\]|[A-Za-z]:)/.test(p) && !/[\u0000-\u001f]/.test(p) && !p.split(/[/\\]/).includes('..');
}

/** A full git object ID: 40 hex characters, or 64 under sha256. */
const OBJECT_ID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/i;

/** The token an open range carries from its start, so a close can name the start it was asked about. */
const RANGE_TOKEN = /^[0-9a-f]{16}$/;

/** A nested repository's directory as a range names it: forward-slashed segments, none empty, `.` or `..`. @param {unknown} v */
const repoDir = (v) => typeof v === 'string' && v !== '' && v.split('/').every((s) => s !== '' && s !== '.' && s !== '..');

/**
 * What is wrong with a story's list of ranges, or null: each entry a `first` and a `last`, each a full object ID, and an empty `last`
 * only on an open range (D-30). The open ranges are the list's tail, after every closed one, and a repository has at most one. An open range may also hold a `token`; an entry a start of an older run wrote has none.
 * An entry of a nested repository also holds `repo`, its directory; the project's own entry holds none.
 * @param {unknown} v
 */
function rangesProblem(v) {
  const shape = 'must be a list of {first, last}, two commit IDs each, and a nested repository\'s entry also its repo directory';
  if (!Array.isArray(v)) return shape;
  /** @type {Set<unknown>} the repositories whose open range was seen; the project's is `undefined` */
  const opened = new Set();
  for (const e of v) {
    if (!plain(e)) return shape;
    const [token, repo] = [Object.hasOwn(e, 'token'), Object.hasOwn(e, 'repo')];
    if (!onlyKeys(/** @type {object} */ (e), ['first', 'last', ...(token ? ['token'] : []), ...(repo ? ['repo'] : [])])) return shape;
    const { first, last } = /** @type {Record<string, unknown>} */ (e);
    if (repo && !repoDir(/** @type {Record<string, unknown>} */ (e).repo)) return 'must name a repository by its directory, forward-slashed with no empty, . or .. segment';
    if (token && (last !== '' || !RANGE_TOKEN.test(String(/** @type {Record<string, unknown>} */ (e).token)))) return 'must hold a token of 16 hex characters only on its open range';
    const full = (/** @type {unknown} */ id) => typeof id === 'string' && OBJECT_ID.test(id);
    if (!full(first)) return 'must hold full commit IDs (40 or 64 hex characters), and a range has a first';
    if (last === '') {
      const at = /** @type {Record<string, unknown>} */ (e).repo;
      if (opened.has(at)) return 'must hold at most one open range for each repository';
      opened.add(at);
    } else if (!full(last) || opened.size) return 'must hold full commit IDs (40 or 64 hex characters), and only the ranges at its end may be open';
  }
  return null;
}

/**
 * What is wrong with a story's `went_back` list, or null: one `{sprint, range, no_commit, result}` for each time a sprint's send-back cleared a build off the story,
 * the build as it stood when it went back.
 * @param {unknown} v
 */
function wentBackProblem(v) {
  const shape = 'must be a list of {sprint, range, no_commit, result}';
  if (!Array.isArray(v)) return shape;
  for (const e of v) {
    if (!plain(e) || !onlyKeys(/** @type {object} */ (e), ['sprint', 'range', 'no_commit', 'result'])) return shape;
    const r = /** @type {Record<string, unknown>} */ (e);
    const bad = kindProblem('sprint-number', r.sprint) ?? kindProblem('commit-ranges', r.range) ?? kindProblem('flag', r.no_commit) ?? kindProblem('text', r.result);
    if (bad) return `${shape}, and an entry ${bad}`;
  }
  return null;
}

/** A sprint's `done_when` (D-07): one `{item, lines}` entry per backlog item, no item twice, each item's lines kept as text. */
function doneWhenProblem(v) {
  const ok = (/** @type {unknown} */ e) => plain(e) && onlyKeys(/** @type {object} */ (e), ['item', 'lines']) && validItemId(/** @type {any} */ (e).item)
    && Array.isArray(/** @type {any} */ (e).lines) && /** @type {any} */ (e).lines.every((/** @type {unknown} */ l) => typeof l === 'string');
  if (!Array.isArray(v) || !v.every(ok)) return 'must be a list of {item, lines}, an item ID like BL-1 and its lines as text';
  return new Set(v.map((e) => e.item)).size === v.length ? null : 'names an item twice';
}

/** What is wrong with one value for its kind, or null. @param {Kind} kind @param {unknown} v */
function kindProblem(kind, v) {
  if (Array.isArray(kind)) return typeof v === 'string' && kind.includes(v) ? null : `must be one of ${kind.join(', ')}`;
  const list = (/** @type {(x: unknown) => boolean} */ ok, /** @type {string} */ what) =>
    Array.isArray(v) && v.every(ok) ? null : `must be a list of ${what}`;
  switch (kind) {
    case 'text': return typeof v === 'string' ? null : 'must be text';
    case 'texts': return list((x) => typeof x === 'string', 'text');
    case 'paths': return list(repoRelative, 'repository-relative paths');
    case 'story-ids': return list(validStoryId, 'story IDs like ST-1');
    case 'unique-story-ids': return list(validStoryId, 'story IDs like ST-1') || (new Set(/** @type {unknown[]} */ (v)).size === /** @type {unknown[]} */ (v).length ? null : 'lists a story twice');
    case 'sprint-number': return typeof v === 'number' && validSprintNumber(v) ? null : 'must be a positive whole number';
    case 'requirement-ids': return requirementsProblem(v);
    case 'spine-decisions': return decisionsProblem(v);
    case 'item-id': return validItemId(v) ? null : 'must be an item ID like BL-1';
    case 'story-id': return validStoryId(v) ? null : 'must be a story ID like ST-1';
    case 'epic-id': return validEpicId(v) ? null : 'must be an epic ID like E-02';
    case 'epic-or-empty': return v === '' || validEpicId(v) ? null : 'must be an epic ID like E-02, or empty';
    case 'branch-or-empty': return v === '' || isBranchName(v) ? null : 'must be a branch name, or empty';
    case 'done-when': return doneWhenProblem(v);
    case 'commit-ranges': return rangesProblem(v);
    case 'went-back': return wentBackProblem(v);
    case 'flag': return typeof v === 'boolean' ? null : 'must be true or false';
    case 'commit': return typeof v === 'string' && OBJECT_ID.test(v) ? null : 'must be a full commit ID';
    case 'commit-or-empty': return v === '' || (typeof v === 'string' && OBJECT_ID.test(v)) ? null : 'must be a full commit ID, or empty';
    case 'branch': return typeof v === 'string' && v !== '' && isBranchName(v) ? null : 'must be a branch name';
    case 'nested-commits':
      return Array.isArray(v) && v.every((e) => plain(e) && repoDir(e.repo) && validStoryId(e.story)
        && Array.isArray(e.commits) && e.commits.every((sha) => typeof sha === 'string' && OBJECT_ID.test(sha))) ? null : 'must list each repository, story and its commits';
    case 'landing-picks':
      return Array.isArray(v) && v.every((e) => plain(e) && onlyKeys(e, ['story', 'picks']) && validStoryId(e.story)
        && Array.isArray(e.picks) && e.picks.every((/** @type {unknown} */ p) => typeof p === 'string' && OBJECT_ID.test(p))) ? null : 'must be a list of {story, picks}';
    case 'size': return v === '' || v === 'S' || v === 'M' || v === 'L' ? null : 'must be S, M or L, or empty';
    case 'item-or-empty': return v === '' || validItemId(v) ? null : 'must be an item ID like BL-1, or empty';
    default: return `has no rule (${String(kind)})`;
  }
}

/**
 * What is wrong with a record against its fields, or null: a missing or unknown field, then a wrong value.
 * @param {unknown} rec @param {Record<string, Kind>} fields
 */
export function recordProblem(rec, fields) {
  if (!plain(rec)) return 'is not a JSON object';
  const r = /** @type {AgileRecord} */ (rec);
  for (const k of Object.keys(r)) if (!(k in fields)) return `has a field it shouldn't: ${k}`;
  for (const [k, kind] of Object.entries(fields)) {
    if (!(k in r)) return `lacks the field ${k}`;
    const bad = kindProblem(kind, r[k]);
    if (bad) return `field ${k} ${bad}`;
  }
  return null;
}

/** @param {string} detail @param {string} [reason] @returns {Refused} */
const no = (detail, reason = 'invalid') => ({ ok: false, reason, detail });

/**
 * One record read back and validated: it is a plain file, parses, fits its fields and carries the ID its file name does.
 * A field in `fill` that the file lacks reads as that value; any other missing field refuses. `adapt` reads an older shape as the current one, on the read alone.
 * @param {string} file @param {Record<string, Kind>} fields @param {string} idKey @param {string | number} id @param {Record<string, unknown>} [fill]
 * @param {(rec: AgileRecord) => void} [adapt]
 * @returns {{ok: true, record: AgileRecord} | Refused}
 */
export function readRecord(file, fields, idKey, id, fill = {}, adapt) {
  let st;
  try { st = lstatSync(file); } catch (e) {
    return /** @type {any} */ (e)?.code === 'ENOENT' ? no(`${file} is not there`, 'no-record') : no(`${file} can't be read: ${/** @type {any} */ (e)?.message}`, 'invalid-record');
  }
  if (!st.isFile()) return no(`${file} is a link or folder, not a record`, 'invalid-record');
  let rec;
  try { rec = JSON.parse(readFileSync(file, 'utf8')); } catch (e) {
    return no(`${file} isn't JSON: ${/** @type {any} */ (e)?.message}`, 'invalid-record');
  }
  if (plain(rec)) {
    for (const [k, v] of Object.entries(fill)) if (!(k in rec)) rec[k] = v;
    adapt?.(rec);
  }
  const bad = recordProblem(rec, fields);
  if (bad) return no(`${file} ${bad}`, 'invalid-record');
  if (rec[idKey] !== id) return no(`${file} says its ${idKey} is ${JSON.stringify(rec[idKey])}, not ${id}`, 'invalid-record');
  return { ok: true, record: rec };
}

/** @param {string} agile @param {string} id */
export function readEpic(agile, id) {
  if (!validEpicId(id)) return no(`${JSON.stringify(id)} is not an epic ID like E-02`, 'bad-id');
  return readRecord(epicFile(agile, id), EPIC_FIELDS, 'id', id, EPIC_FILL);
}

/** @param {string} agile @param {string} id */
export function readStory(agile, id) {
  if (!validStoryId(id)) return no(`${JSON.stringify(id)} is not a story ID like ST-1`, 'bad-id');
  return readRecord(storyRecord(agile, id), STORY_FIELDS, 'id', id, STORY_FILL, legacyRange);
}

/** @param {string} file @param {AgileRecord} rec */
export function writeRecord(file, rec) {
  makeDir(dirname(file));
  atomicWrite(file, `${JSON.stringify(rec, null, 2)}\n`);
}

/** A record's file text, as writeRecord writes it. @param {unknown} rec */
const recordText = (rec) => `${JSON.stringify(rec, null, 2)}\n`;

/**
 * What a redo journal holds wrong, or null: `{writes: [{path, text}]}`, each path inside the agile folder, relative to it and one of the record paths, each text a string, and a text bound for backlog.json or a story file valid for that record.
 * @param {string} agile @param {unknown} rec @returns {string | null}
 */
function journalProblem(agile, rec) {
  if (!plain(rec)) return 'is not a JSON object';
  const r = /** @type {AgileRecord} */ (rec);
  for (const k of Object.keys(r)) if (k !== 'writes') return `has a field it shouldn't: ${k}`;
  if (!Array.isArray(r.writes)) return 'lacks a writes list';
  for (const w of r.writes) {
    if (!plain(w) || Object.keys(w).length !== 2 || !Object.hasOwn(w, 'path') || !Object.hasOwn(w, 'text')) return 'holds a write that is not {path, text}';
    if (typeof w.text !== 'string') return `holds a write to ${JSON.stringify(w.path)} whose text is not a string`;
    if (!insideAgile(agile, w.path)) return `holds a write to ${JSON.stringify(w.path)}, which is not a path inside the agile folder`;
    const link = linkInside(agile, w.path);
    if (link) return `holds a write to ${JSON.stringify(w.path)} through ${link}, which is a link, so the write could land outside the agile folder`;
    const stuck = blockedBy(agile, w.path);
    if (stuck) return `holds a write to ${JSON.stringify(w.path)}, which ${stuck} stands in the way of: a file where a folder is needed, or a folder where the file goes`;
    const said = contentProblem(agile, w);
    if (said) return said;
    if (!isRecordPath(w.path)) return `holds a write to ${JSON.stringify(w.path)}, which is not a record a journal may write`;
  }
  return null;
}

/** A path is relative and lands under the agile folder, not on it. @param {string} agile @param {unknown} path */
function insideAgile(agile, path) {
  return repoRelative(path) && resolve(agile, /** @type {string} */ (path)).startsWith(`${resolve(agile)}${sep}`);
}

/** What a write's path and text hold wrong beyond where it lands (letter-case twin, invalid record text), as the journal says it, or null. @param {string} agile @param {{path: string, text: string}} w @returns {string | null} */
function contentProblem(agile, w) {
  const twin = caseVariantOf(agile, w.path);
  if (twin) return `holds a write to ${JSON.stringify(w.path)}, which differs from ${twin} only in letter case, so on a case-insensitive volume it would replace that record unchecked`;
  const wrong = textProblem(agile, w);
  return wrong ? `holds a write to ${JSON.stringify(w.path)} whose text ${wrong}` : null;
}


/** The backlog or story file a path matches when letter case is ignored but not when it's exact, else null. @param {string} agile @param {string} path @returns {string | null} */
function caseVariantOf(agile, path) {
  const at = resolve(agile, path);
  const backlog = resolve(backlogFile(agile));
  if (at !== backlog && at.toLowerCase() === backlog.toLowerCase()) return backlog;
  const parts = relative(resolve(agile), at).split(sep);
  if (parts.length !== 2 || parts[0].toLowerCase() !== 'stories') return null;
  const id = storyIdOfFile(parts[1].toUpperCase().replace(/\.JSON$/, '.json'));
  const story = id === null ? null : resolve(storyRecord(agile, id));
  return story !== null && at !== story ? story : null;
}

/** What a write's text holds wrong for the record its path names, or null; any other path is not checked. @param {string} agile @param {{path: string, text: string}} w @returns {string | null} */
function textProblem(agile, w) {
  const at = resolve(agile, w.path);
  const story = dirname(at) === resolve(storiesDir(agile)) ? storyIdOfFile(basename(at)) : null;
  if (at !== resolve(backlogFile(agile)) && story === null) return null;
  let rec;
  try { rec = JSON.parse(w.text); } catch (e) { return `isn't JSON: ${/** @type {any} */ (e)?.message}`; }
  if (story === null) {
    const bad = backlogProblem(fillItems(rec));
    return bad ? `isn't a valid backlog: ${bad}` : null;
  }
  // Validate the story with the same defaults as a read.
  const whole = plain(rec) ? { ...STORY_FILL, ...rec } : rec;
  if (plain(whole)) legacyRange(whole);
  const bad = recordProblem(whole, STORY_FIELDS) ?? (whole.id === story ? null : `says its id is ${JSON.stringify(whole.id)}, not ${story}`);
  return bad ? `isn't a valid story: ${bad}` : null;
}

/** The first folder on a journal path, below the agile folder, that is a link; null when none is, or the path stops at a folder not made yet. @param {string} agile @param {string} path @returns {string | null} */
function linkInside(agile, path) {
  let at = agile;
  for (const seg of path.split(/[\\/]/).slice(0, -1)) {
    at = join(at, seg);
    try { if (lstatSync(at).isSymbolicLink()) return at; } catch (e) {
      return /** @type {any} */ (e)?.code === 'ENOENT' ? null : at;
    }
  }
  return null;
}

/** The first thing on a journal path that can't take the write: a parent that is not a folder, or the file's own place held by a folder. Null when the way is clear or not made yet. @param {string} agile @param {string} path @returns {string | null} */
function blockedBy(agile, path) {
  const segs = path.split(/[\\/]/);
  let at = agile;
  for (const [i, seg] of segs.entries()) {
    at = join(at, seg);
    let st;
    try { st = lstatSync(at); } catch (e) { return /** @type {any} */ (e)?.code === 'ENOENT' ? null : at; }
    if (i < segs.length - 1 ? !st.isDirectory() : st.isDirectory()) return at;
  }
  return null;
}

/** Where a write's parent folder really is when that isn't inside the agile folder, else null. The folder must exist. @param {string} agile @param {string} path */
function realOutside(agile, path) {
  const home = realpathSync(agile);
  const parent = realpathSync(dirname(join(agile, path)));
  return parent === home || parent.startsWith(`${home}${sep}`) ? null : parent;
}

/** Where this agile folder's redo journal is: inside the working tree's git folder when there is one, where no commit can put a file, else beside the records. @param {string} agile */
function journalFile(agile) {
  return gitJournalFile(agile) ?? pendingFile(agile);
}

/**
 * Every write of a journal made again in order, then the journal removed; each is a file's whole text, so a replay is safe to repeat.
 * The links are checked again right before each write, since a folder can become one after the journal was validated; a write that would land outside refuses and the journal stays.
 * `file` is the journal being applied: the one written or read, not one found again, so its name in a refusal and the file removed at the end are that same one.
 * @param {string} agile @param {{path: string, text: string}[]} writes @param {string} file @returns {Refused | null}
 */
export function applyJournal(agile, writes, file) {
  for (const w of writes) {
    const swapped = linkInside(agile, w.path);
    if (swapped) return no(`${file} holds a write to ${JSON.stringify(w.path)} through ${swapped}, which is a link, so it was not made`, 'invalid-journal');
    try {
      makeDir(dirname(join(agile, w.path)));
      const outside = realOutside(agile, w.path);
      if (outside) return no(`${file} holds a write to ${JSON.stringify(w.path)} whose folder is really ${outside}, outside the agile folder, so it was not made`, 'invalid-journal');
      atomicWrite(join(agile, w.path), w.text);
    } catch (e) {
      // a file system that refuses a write is a refusal the call can say, not a throw out of every later locked call
      return { ...no(`${file} holds a write to ${JSON.stringify(w.path)} that the file system refused: ${/** @type {any} */ (e)?.message}`, 'invalid-journal'),
        hint: `clear what stands in that path, or remove ${file} if its writes are not wanted, then re-run` };
    }
  }
  unlinkFile(file);
  return null;
}

/** A journal left by a write that was interrupted is finished before anything else; null when none is there, else the refusal. @param {string} agile @returns {Refused | null} */
function replayPending(agile) {
  const git = gitJournalFile(agile);
  const file = git ?? pendingFile(agile);
  // a git working tree with no safe place for a journal writes one at pendingFile, and a locked call never replays one found there
  const walled = git === null && gitTreeWithoutJournal(agile);
  if (git !== null || walled) {
    // a pending.json in the agile folder came with a commit or an older Cadence, not from this machine's own journal
    const stray = pendingFile(agile);
    let found = true;
    try { lstatSync(stray); } catch (e) { found = /** @type {any} */ (e)?.code !== 'ENOENT'; }
    if (found && walled) {
      return { ...no(`${stray} is in a repository that keeps its git folder inside its working tree, so it is never replayed`, 'invalid-journal'),
        hint: `this repository keeps its git folder inside its working tree, so a journal in ${stray} can't be told from one a commit brought; look at it, remove it, and re-run; nothing was written` };
    }
    if (found) {
      return { ...no(`${stray} is not where this machine keeps its journal, so it is never replayed`, 'invalid-journal'),
        hint: `look at ${stray}, remove it, and re-run; nothing was written` };
    }
  }
  let st;
  try { st = lstatSync(file); } catch (e) {
    return /** @type {any} */ (e)?.code === 'ENOENT' ? null : no(`${file} can't be read: ${/** @type {any} */ (e)?.message}`, 'invalid-journal');
  }
  if (!st.isFile()) return no(`${file} is a link or folder, not a journal`, 'invalid-journal');
  let rec;
  try { rec = JSON.parse(readFileSync(file, 'utf8')); } catch (e) {
    return no(`${file} isn't JSON: ${/** @type {any} */ (e)?.message}`, 'invalid-journal');
  }
  const bad = journalProblem(agile, rec);
  if (bad) return no(`${file} ${bad}`, 'invalid-journal');
  return applyJournal(agile, rec.writes, file);
}

/**
 * `fn` under the agile folder's one lock, so a read and the write that depends on it are one step. A journal an interrupted write left is
 * finished first, and one that doesn't validate refuses the call before `fn` runs.
 * @template T @param {string} agile @param {() => T} fn @returns {T | Refused}
 */
export function underAgileLock(agile, fn) {
  const held = withPlanningFileLock(agileLockFile(agile), () => replayPending(agile) ?? fn(), 'agile-locked');
  return held.ok === false ? no(held.detail, held.reason) : held.value;
}

/**
 * A locked call's several files, written as one: the journal holding every write goes down first, then each write in order, then the journal
 * goes, so an interruption leaves a journal the next locked call finishes. Runs inside the caller's lock and takes none.
 * @param {string} agile @param {{path: string, text: string}[]} writes each path inside the agile folder, each text that file's whole new content
 * @returns {{ok: true} | Refused}
 */
export function writeTogether(agile, writes) {
  const journal = { writes: writes.map((w) => ({ path: relative(agile, w.path), text: w.text })) };
  const bad = journalProblem(agile, journal);
  if (bad) return no(`the writes ${bad}`, 'invalid-journal');
  makeDir(agile);
  const file = journalFile(agile);
  atomicWrite(file, `${JSON.stringify(journal, null, 2)}\n`);
  return applyJournal(agile, journal.writes, file) ?? { ok: /** @type {const} */ (true) };
}

/** A record's epic reads valid, or the refusal naming it. @param {string} agile @param {string} epic @returns {Refused | null} */
export function epicRefusal(agile, epic) {
  if (epic === '') return null;
  const got = readEpic(agile, epic);
  return got.ok === false ? no(`${epic} has no valid record: ${got.detail}`, 'unknown-epic') : null;
}

/** @param {unknown} input @param {readonly string[]} allowed @param {readonly string[]} required @returns {string | null} */
function inputProblem(input, allowed, required) {
  if (!plain(input)) return 'the payload is not a JSON object';
  for (const k of Object.keys(/** @type {object} */ (input))) if (!allowed.includes(k)) return `the payload has a field that isn't set here: ${k}`;
  for (const k of required) if (!(k in /** @type {object} */ (input))) return `the payload lacks the field ${k}`;
  return null;
}

/** Make an epic. The ID comes from the design; it starts open. @param {string} agile @param {unknown} input @returns {{ok: true, record: AgileRecord} | Refused} */
export function makeEpic(agile, input) {
  const bad = inputProblem(input, ['id', 'name', 'outcome'], ['id', 'name', 'outcome']);
  if (bad) return no(bad);
  const { id, name, outcome } = /** @type {AgileRecord} */ (input);
  if (!validEpicId(id)) return no(`${JSON.stringify(id)} is not an epic ID like E-02`, 'bad-id');
  /** @type {AgileRecord} */
  const rec = { id, name, outcome, status: 'open', requirements: [], spine_decisions: [], source: '' };
  const wrong = recordProblem(rec, EPIC_FIELDS);
  if (wrong) return no(`the epic ${wrong}`);
  return underAgileLock(agile, () => {
    const file = epicFile(agile, id);
    try { lstatSync(file); return no(`${file} is already there`, 'exists'); } catch { /* nothing by that ID yet */ }
    writeRecord(file, rec);
    return readRecord(file, EPIC_FIELDS, 'id', id, EPIC_FILL);
  });
}

/** The next story ID: one more than the highest record in the stories folder, the project's one counter. @param {string} agile */
/**
 * Every story record in the stories folder, read and validated, since nothing indexes them (D-09). A record that doesn't read
 * valid is listed in `bad` with its detail, so a caller that needs every link can refuse by name.
 * @param {string} agile @returns {{records: Map<string, any>, bad: {id: string, detail: string}[]}}
 */
export function allStories(agile) {
  /** @type {string[]} */
  let names = [];
  try { names = readdirSync(storiesDir(agile)); } catch {  }
  const records = new Map();
  const bad = [];
  // code-unit order, what bare .sort() gave; localeCompare would reshuffle it by locale
  for (const name of names.sort(byCodeUnit)) {
    const id = storyIdOfFile(name);
    if (id === null) continue;
    const got = readStory(agile, id);
    if (got.ok) records.set(id, got.record); else bad.push({ id, detail: String(/** @type {any} */ (got).detail) });
  }
  return { records, bad };
}

/** The first cycle in the builds-on links, as the story IDs along it, or null. @param {Map<string, string[]>} links */
function buildsOnCycle(links) {
  const state = new Map();
  /** @type {string[]} */
  const path = [];
  /** @param {string} id @returns {string[] | null} */
  const walk = (id) => {
    state.set(id, 1);
    path.push(id);
    for (const next of links.get(id) ?? []) {
      if (state.get(next) === 1) return [...path.slice(path.indexOf(next)), next];
      if (!state.has(next)) {
        const found = walk(next);
        if (found) return found;
      }
    }
    path.pop();
    state.set(id, 2);
    return null;
  };
  for (const id of links.keys()) {
    if (!state.has(id)) {
      const found = walk(id);
      if (found) return found;
    }
  }
  return null;
}

/**
 * D-17's write-time rule, run inside the lock before anything is written: every ID `buildsOn` lists is a story record that reads
 * valid, and the links of all the stories as they would stand after the write form no cycle. `self` is the story being
 * replaced, or null for a new one, which nothing builds on yet.
 * @param {string} agile @param {string | null} self @param {string[]} buildsOn
 */
function buildsOnRefusal(agile, self, buildsOn) {
  const { records, bad } = allStories(agile);
  const broken = new Set(bad.map((b) => b.id));
  const unknown = buildsOn.filter((id) => !records.has(id) && !broken.has(id));
  if (unknown.length) return no(`builds_on names ${unknown.join(', ')}, which ${unknown.length === 1 ? 'has' : 'have'} no story record`, 'unknown-story');
  const named = bad.filter((b) => buildsOn.includes(b.id));
  if (named.length) return no(`builds_on names a story that doesn't read valid: ${named.map((b) => b.detail).join('; ')}`, 'unknown-story');
  if (bad.length) return no(`a story's links can't be checked while ${bad.map((b) => b.id).join(', ')} doesn't read valid: ${bad[0].detail}`, 'invalid-record');
  const links = new Map([...records].map(([id, r]) => [id, r.builds_on]));
  if (self !== null) links.set(self, buildsOn);
  const cycle = buildsOnCycle(links);
  return cycle ? no(`builds_on would close a cycle: ${cycle.join(' -> ')}`, 'builds-cycle') : null;
}

function nextStoryId(agile) {
  let top = 0;
  /** @type {string[]} */
  let names = [];
  try { names = readdirSync(storiesDir(agile)); } catch { /* no stories yet */ }
  for (const name of names) {
    const id = storyIdOfFile(name);
    const n = id === null ? null : storyIdNumber(id);
    if (n !== null && n > top) top = n;
  }
  return storyId(top + 1);
}

/** Seed a missing backlog from waiting stories in ID order. @param {string} agile @returns {{ok: true, backlog: import('./agile-backlog.mjs').Backlog} | Refused} */
export function readBacklogOrSeed(agile) {
  const file = backlogFile(agile);
  try { lstatSync(file); return readBacklog(file); } catch (e) {
    if (/** @type {any} */ (e)?.code !== 'ENOENT') return readBacklog(file);
  }
  const { records, bad } = allStories(agile);
  if (bad.length) return no(`there is no ${file}, and what is waiting can't be listed from the stories while ${bad[0].id} doesn't read valid: ${bad[0].detail}`, 'invalid-record');
  const held = new Set();
  for (const n of sprintNumbers(agile)) {
    const got = readSprint(agile, n);
    if (got.ok === false) return got;
    if (got.record.status !== 'closed') for (const id of got.record.stories) held.add(id);
  }
  const waiting = [...records.values()].filter((r) => r.status === 'backlog' || (r.status === 'ready' && !held.has(r.id)));
  waiting.sort((a, b) => (storyIdNumber(a.id) ?? 0) - (storyIdNumber(b.id) ?? 0));
  return { ok: true, backlog: { order: waiting.map((r) => r.id), items: [] } };
}

/**
 * Make a story, backlog, with the next ID. A story that names an epic needs that epic's record to read valid.
 * @param {string} agile @param {unknown} input @returns {{ok: true, record: AgileRecord} | Refused}
 */
export function makeStory(agile, input) {
  const bad = inputProblem(input, [...STORY_CONTENT, 'epic'], ['delivers', 'acceptance', 'files', 'builds_on']);
  if (bad) return no(bad);
  const given = /** @type {AgileRecord} */ (input);
  /** @type {AgileRecord} */
  const content = { epic: '', size: '', plan: '', result: '', requirements: [] };
  for (const k of [...STORY_CONTENT, 'epic']) if (k in given) content[k] = given[k];
  const wrong = recordProblem({ id: 'ST-1', status: 'backlog', item: '', ...freshBuild(), ...content }, STORY_FIELDS);
  if (wrong) return no(`the story ${wrong}`);
  // a story just made is in no sprint, so a plan can't come with it
  if (content.plan !== '') return planNeedsSprint('a new story is in no sprint, and a plan is saved only for a story in an open sprint');
  return underAgileLock(agile, () => {
    const gone = epicRefusal(agile, content.epic);
    if (gone) return gone;
    const unbuilt = buildsOnRefusal(agile, null, content.builds_on);
    if (unbuilt) return unbuilt;
    const id = nextStoryId(agile);
    const rec = { id, delivers: content.delivers, acceptance: content.acceptance, files: content.files, builds_on: content.builds_on,
      epic: content.epic, size: content.size, item: '', plan: content.plan, result: content.result, status: 'backlog', ...freshBuild(), requirements: content.requirements };
    // a story just made is waiting, so it goes at the bottom of the backlog under the same lock (D-12)
    const had = readBacklogOrSeed(agile);
    if (had.ok === false) return had;
    const wrote = writeTogether(agile, [{ path: storyRecord(agile, id), text: recordText(rec) }, { path: backlogFile(agile), text: recordText(appendEntry(had.backlog, id)) }]);
    if (wrote.ok === false) return wrote;
    return readRecord(storyRecord(agile, id), STORY_FIELDS, 'id', id);
  });
}

/**
 * D-24's four conditions for a story that is ready or later: an acceptance line, a files list, a size of S or M, and builds-on links
 * `buildsOnRefusal` passes. One refusal names every gap. A size of L is refused only here (D-25).
 * @param {string} agile @param {AgileRecord} rec @returns {Refused | null}
 */
function refinedRefusal(agile, rec) {
  const gaps = [];
  if (!rec.acceptance.length) gaps.push('it has no acceptance line');
  if (!rec.files.length) gaps.push('its files list is empty');
  if (rec.size === '') gaps.push('it has no size');
  else if (rec.size === 'L') gaps.push('its size is L, which is split before it is ready');
  const unbuilt = buildsOnRefusal(agile, rec.id, rec.builds_on);
  if (unbuilt) gaps.push(unbuilt.detail);
  return gaps.length ? no(`${rec.id} isn't refined: ${gaps.join('; ')}`, 'not-refined') : null;
}

/**
 * Replace the fields of a story's content that the payload carries. Its ID, epic, item and status are not here: the epic is the
 * link a sprint was checked against, the item is set only by a cut, and a status moves only through the transition table.
 * `changed` names each field whose value differs from before, a plan mark the edit took away included.
 * @param {string} agile @param {string} id @param {unknown} input @returns {{ok: true, record: AgileRecord, changed: string[], added: string[]} | Refused}
 */
export function editStory(agile, id, input) {
  if (!validStoryId(id)) return no(`${JSON.stringify(id)} is not a story ID like ST-1`, 'bad-id');
  const bad = inputProblem(input, STORY_CONTENT, []);
  if (bad) return no(bad);
  const given = /** @type {AgileRecord} */ (input);
  if (Object.keys(given).length === 0) return no('the payload carries no field to replace');
  return underAgileLock(agile, () => {
    const had = readStory(agile, id);
    if (had.ok === false) return had;
    // S-07: a plan is saved for a story in an open sprint; an empty plan clears the field and is allowed anywhere
    if (typeof given.plan === 'string' && given.plan !== '') {
      const sprint = openSprintOf(agile, id);
      if (sprint.ok === false) return sprint.reason === 'no-sprint' ? planNeedsSprint(`${id} isn't in a sprint that's still open, and a plan is saved only for a story in one`) : sprint;
    }
    const rec = { ...had.record, ...given };
    const added = typeof given.plan === 'string' && Array.isArray(rec.files)
      ? planPaths(given.plan).filter((path) => !rec.files.includes(path)) : [];
    if (added.length) rec.files = [...rec.files, ...added];
    // a result was written for the acceptance lines as they stood, so new lines drop it unless the payload carries one: a stale check never pairs with an edited line
    if ('acceptance' in given && !('result' in given) && JSON.stringify(given.acceptance) !== JSON.stringify(had.record.acceptance)) rec.result = '';
    // a checked and reviewed plan is that plan only: a new one has to go through both again
    if ('plan' in given && !('planned' in given) && given.plan !== had.record.plan) rec.planned = false;
    const wrong = recordProblem(rec, STORY_FIELDS);
    if (wrong) return no(`the story ${wrong}`);
    const unbuilt = 'builds_on' in given ? buildsOnRefusal(agile, id, rec.builds_on) : null;
    if (unbuilt) return unbuilt;
    // a story past backlog stays refined, so an L never reaches ready by an edit either (D-25)
    const unrefined = rec.status === 'backlog' ? null : refinedRefusal(agile, rec);
    if (unrefined) return unrefined;
    writeRecord(storyRecord(agile, id), rec);
    const now = readRecord(storyRecord(agile, id), STORY_FIELDS, 'id', id);
    if (now.ok === false) return now;
    const changed = Object.keys(now.record).filter((k) => JSON.stringify(now.record[k]) !== JSON.stringify(had.record[k]));
    return { ...now, changed, added };
  });
}

/** @param {string} agile @param {string} id @param {number} n @param {string[]} paths @param {(path: string) => {ok: true, repo: string | null} | Refused} locate @param {(repo: string) => {ok: true, sha: string} | Refused} tip */
export function extendLease(agile, id, n, paths, locate, tip) {
  return underAgileLock(agile, () => {
    const sprint = readSprint(agile, n);
    if (sprint.ok === false) return sprint;
    if (!sprint.record.stories.includes(id)) return no(`sprint ${n} doesn't list ${id}`, 'not-in-sprint');
    const had = readStory(agile, id);
    if (had.ok === false) return had;
    const rec = had.record;
    if (rec.status !== 'in-progress') return no(`${id} is ${rec.status}, and only a build in progress extends its lease`, 'bad-move');
    const others = [];
    for (const other of sprint.record.stories) {
      if (other === id) continue;
      const got = readStory(agile, other);
      if (got.ok === false) return got;
      others.push(got.record);
    }
    const files = [...rec.files];
    const range = [...rec.range];
    const added = [];
    const opened = [];
    for (const path of new Set(paths)) {
      if (!repoRelative(path) || path.includes('\\') || path.replace(/\/$/, '').split('/').some((part) => !part || part === '.')) {
        return no(`${JSON.stringify(path)} is not a project-relative path`, 'bad-args');
      }
      const owner = others.find((r) => ['in-progress', 'review'].includes(r.status) && r.files.some((f) => intersects(f, path)));
      if (owner) return { ...no(`${owner.id} holds ${path}`, 'claimed-by'), story: owner.id, path };
      const at = locate(path);
      if (at.ok === false) return at;
      const repo = at.repo;
      if (repo && !range.some((r) => r.repo === repo && !r.last)) {
        const busy = others.find((r) => r.range.some((e) => e.repo === repo && !e.last));
        if (busy) return no(`${busy.id} holds an open range in ${repo}`, 'range-open');
        const head = tip(repo);
        if (head.ok === false) return head;
        range.push({ repo, first: head.sha, last: '', token: randomBytes(8).toString('hex') });
        opened.push(repo);
      }
      if (!files.includes(path)) { files.push(path); added.push(path); }
    }
    if (added.length || opened.length) writeRecord(storyRecord(agile, id), { ...rec, files, range });
    return { ok: /** @type {const} */ (true), added, opened, files };
  });
}

/** @param {string} agile @param {string | number} n */
export function readSprint(agile, n) {
  if (!validSprintNumber(n)) return no(`${JSON.stringify(n)} is not a sprint number like 1`, 'bad-id');
  return readRecord(sprintFile(agile, n), SPRINT_FIELDS, 'number', Number(n), SPRINT_FILL);
}

/** The sprint numbers that have a folder, ascending. @param {string} agile @returns {number[]} */
export function sprintNumbers(agile) {
  /** @type {string[]} */
  let names = [];
  try { names = readdirSync(sprintsDir(agile)); } catch { /* no sprints yet */ }
  /** @type {number[]} */
  const out = [];
  for (const name of names) {
    const n = sprintNumberOfDir(name);
    if (n !== null) out.push(n);
  }
  return out.sort((a, b) => a - b);
}

/**
 * Every sprint record but `self`'s, read; one that can't be read can't be ruled out, so it refuses.
 * @param {string} agile @param {number | null} self @returns {{ok: true, others: AgileRecord[]} | Refused}
 */
function otherSprints(agile, self) {
  /** @type {AgileRecord[]} */
  const others = [];
  for (const n of sprintNumbers(agile)) {
    if (n === self) continue;
    const got = readSprint(agile, n);
    if (got.ok === false) return got;
    others.push(got.record);
  }
  return { ok: true, others };
}

/**
 * Whether these stories may sit in this sprint: each reads valid, each is in the sprint's epic or in none, and none is
 * listed by another sprint that isn't closed. Every sprint record is read, since a story holds no sprint (D-09), and one
 * that can't be read can't be ruled out, so it refuses. `self` is the sprint the stories join, or null when it is being made.
 * @param {string} agile @param {string} epic the sprint's epic, or '' @param {string[]} ids @param {number | null} self @returns {Refused | null}
 */
export function storiesRefusal(agile, epic, ids, self) {
  const read = otherSprints(agile, self);
  if (read.ok === false) return read;
  const others = read.others;
  const where = self === null ? 'the sprint' : `sprint ${self}`;
  for (const id of ids) {
    const got = readStory(agile, id);
    if (got.ok === false) return got.reason === 'no-record' ? no(`${id} has no record`, 'unknown-story') : got;
    const theirs = got.record.epic;
    if (theirs !== '' && theirs !== epic) {
      return no(`${id} is in epic ${theirs}, but ${where} ${epic === '' ? 'has no epic' : `is epic ${epic}`}`, 'epic-mismatch');
    }
    const held = others.find((o) => o.status !== 'closed' && o.stories.includes(id));
    if (held) return no(`${id} is already in sprint ${held.number}, which isn't closed`, 'story-taken');
  }
  return null;
}

/**
 * Only a ready story goes into a sprint: one still in the backlog has no approved size, and one past ready is already being built or done.
 * `makeSprint` and the set check both run it, so the listing's prose isn't the only thing keeping an unrefined story out. Each must read valid.
 * @param {string} agile @param {string[]} ids @returns {Refused | null}
 */
export function notReadyRefusal(agile, ids) {
  const lines = [];
  for (const id of ids) {
    const got = readStory(agile, id);
    if (got.ok === false) return got;
    if (got.record.status !== 'ready') lines.push(`${id} is ${got.record.status}`);
  }
  return lines.length ? no(`${lines.join('; ')}, and a sprint takes only ready stories`, 'not-ready') : null;
}

/**
 * A held story stays out of a sprint until refinement splits it or lifts its hold: it would reach the review unbuilt, since a hold doesn't block the review.
 * `makeSprint` and the set check both run it, as they run `notReadyRefusal`. Each must read valid.
 * @param {string} agile @param {string[]} ids @returns {Refused | null}
 */
export function heldRefusal(agile, ids) {
  const lines = [];
  for (const id of ids) {
    const got = readStory(agile, id);
    if (got.ok === false) return got;
    if (got.record.held !== '') lines.push(`${id} is held: ${got.record.held}`);
  }
  if (lines.length === 0) return null;
  return { ...no(`${lines.join('; ')}, and a sprint takes no held story`, 'held'), hint: 'refine it with /cad-next, which splits it or lifts its hold, or leave it out of the set, then re-run; nothing was written' };
}

/**
 * D-09's builds-on rule for a set of stories: none builds on a story that is neither done nor in the set. `makeSprint` runs it inside its
 * lock and the check of a suggested set runs this same function, so the check and the write can't disagree. Each story must read valid.
 * @param {string} agile @param {string[]} ids @returns {Refused | null}
 */
export function setBuildsOnRefusal(agile, ids) {
  const inSet = new Set(ids);
  const lines = [];
  for (const id of ids) {
    const got = readStory(agile, id);
    if (got.ok === false) return got;
    const waiting = notDone(agile, got.record.builds_on.filter((/** @type {string} */ b) => !inSet.has(b)));
    if (waiting.length) lines.push(`${id} builds on ${waiting.join(', ')}, which ${waiting.length === 1 ? "isn't" : "aren't"} done or in the set`);
  }
  return lines.length ? no(lines.join('; '), 'waiting') : null;
}

/**
 * Make a sprint, planned, with the next number on the project's one counter. Its epic is set here and never changes.
 * @param {string} agile @param {unknown} input {epic?, stories?} @returns {{ok: true, record: AgileRecord} | Refused}
 */
export function makeSprint(agile, input) {
  const bad = inputProblem(input, ['epic', 'stories'], []);
  if (bad) return no(bad);
  const given = /** @type {AgileRecord} */ (input);
  const epic = 'epic' in given ? given.epic : '';
  const stories = 'stories' in given ? given.stories : [];
  const wrong = recordProblem({ number: 1, epic, stories, status: 'planned', review: '', branch: '', done_when: [] }, SPRINT_FIELDS);
  if (wrong) return no(`the sprint ${wrong}`);
  return underAgileLock(agile, () => {
    const gone = epicRefusal(agile, epic);
    if (gone) return gone;
    const refused = storiesRefusal(agile, epic, stories, null) ?? notReadyRefusal(agile, stories) ?? heldRefusal(agile, stories) ?? setBuildsOnRefusal(agile, stories);
    if (refused) return refused;
    const numbers = sprintNumbers(agile);
    const number = (numbers.length ? numbers[numbers.length - 1] : 0) + 1;
    const had = readBacklogOrSeed(agile);
    if (had.ok === false) return had;
    // the lines are worked out here and nowhere else (D-06); a story read above is valid, and a standalone one has no item
    /** @type {{item: string, lines: string[]}[]} */
    const done_when = [];
    for (const id of stories) {
      const read = readStory(agile, id);
      const item = read.ok === false ? '' : read.record.item;
      const lines = had.backlog.items.find((it) => it.id === item)?.done_when ?? [];
      if (item !== '' && lines.length && !done_when.some((e) => e.item === item)) done_when.push({ item, lines: [...lines] });
    }
    const wrote = writeTogether(agile, [{ path: sprintFile(agile, number), text: recordText({ number, epic, stories, status: 'planned', review: '', branch: '', done_when }) },
      { path: backlogFile(agile), text: recordText(removeEntries(had.backlog, stories)) }]);
    if (wrote.ok === false) return wrote;
    return readRecord(sprintFile(agile, number), SPRINT_FIELDS, 'number', number, SPRINT_FILL);
  });
}

/** The sprint states that still take a story. */
const ADDS_OPEN = ['planned', 'building'];

/**
 * Add one story to a sprint: the same checks a make runs, and a story the sprint already lists is refused. A story cut from a backlog item is refused too. A sprint in review
 * or closed takes none, so no story joins after the done check. Only the sprint record is written, since the sprint owns the link.
 * @param {string} agile @param {string | number} number @param {string} story @returns {{ok: true, record: AgileRecord} | Refused}
 */
export function addStoryToSprint(agile, number, story) {
  if (!validSprintNumber(number)) return no(`${JSON.stringify(number)} is not a sprint number like 1`, 'bad-id');
  if (!validStoryId(story)) return no(`${JSON.stringify(story)} is not a story ID like ST-1`, 'bad-id');
  return underAgileLock(agile, () => {
    const had = readSprint(agile, number);
    if (had.ok === false) return had;
    // the done check on the move to in review holds only while no story joins after it
    if (!ADDS_OPEN.includes(had.record.status)) return no(`sprint ${number} is ${had.record.status}, and only a planned or building sprint takes a story`, 'sprint-shut');
    if (had.record.stories.includes(story)) return no(`sprint ${number} already lists ${story}`, 'story-listed');
    const refused = storiesRefusal(agile, had.record.epic, [story], Number(number));
    if (refused) return refused;
    // a cut story would bring its item's lines, and the sprint's done_when is fixed at planning (D-08)
    const cut = readStory(agile, story);
    if (cut.ok && cut.record.item !== '') {
      return { ok: false, reason: 'story-cut', detail: `${story} was cut from ${cut.record.item}, and a planned sprint's done-when lines are fixed at planning`, hint: `${story} waits for the next sprint's planning; only a standalone story joins this sprint` };
    }
    const listed = readBacklogOrSeed(agile);
    if (listed.ok === false) return listed;
    const wrote = writeTogether(agile, [{ path: sprintFile(agile, number), text: recordText({ ...had.record, stories: [...had.record.stories, story] }) },
      { path: backlogFile(agile), text: recordText(removeEntries(listed.backlog, [story])) }]);
    if (wrote.ok === false) return wrote;
    return readRecord(sprintFile(agile, number), SPRINT_FIELDS, 'number', Number(number), SPRINT_FILL);
  });
}

/**
 * Fix-inside as one write (D-39): ready standalone stories are made, put last in a sprint that is in review or building, and a sprint in review goes back to
 * building with its outcome cleared. The input is one story, or a set `{stories: [...]}` shaped as a cut's stories are, where a builds-on entry is a story ID
 * or an earlier place of the list. Every check `makeStory`, `moveStory`'s move to ready, `addStoryToSprint` and `moveSprint` make comes before the write, and
 * the set's stories, the sprint and the backlog go down as one journaled write, so a refusal leaves every file as it was and an interruption leaves none of
 * the set or all of it. A fix story builds only on a story that is done or in the sprint, an earlier place of the set counting as in it (`setBuildsOnRefusal`'s
 * rule). A sprint in review takes a story only through here, because the move to building is made in the same write (see `addStoryToSprint`). No done story is
 * read for writing and the sprint's done_when stays as planned (D-08, D-13). `merged` (handed in, since this file runs no git child) is asked about a sprint in review
 * and answers the refusal when its accepted work already went into the release branch: that merge-back is the old acceptance's, and would pass for the fix work's.
 * @param {string} agile @param {string | number} number @param {unknown} input what `makeStory` takes, without an epic, or `{stories: [...]}` of those
 * @param {(sprint: AgileRecord) => Refused | null} [merged]
 * @returns {{ok: true, record: AgileRecord | AgileRecord[], sprint: AgileRecord} | Refused}
 */
export function makeFixStory(agile, number, input, merged) {
  if (!validSprintNumber(number)) return no(`${JSON.stringify(number)} is not a sprint number like 1`, 'bad-id');
  const set = plain(input) && 'stories' in /** @type {object} */ (input);
  /** @type {AgileRecord[]} */
  let entries;
  if (set) {
    const wrong = cutProblem(input);
    if (wrong) return no(wrong);
    entries = /** @type {AgileRecord[]} */ (/** @type {AgileRecord} */ (input).stories);
  } else {
    const bad = inputProblem(input, STORY_CONTENT, ['delivers', 'acceptance', 'files', 'builds_on']);
    if (bad) return no(bad);
    const given = /** @type {AgileRecord} */ (input);
    const wrong = recordProblem({ id: 'ST-1', status: 'ready', item: '', epic: '', ...freshBuild(), size: '', plan: '', result: '', requirements: [], ...given }, STORY_FIELDS);
    if (wrong) return no(`the story ${wrong}`);
    entries = [given];
  }
  return underAgileLock(agile, () => {
    const had = readSprint(agile, number);
    if (had.ok === false) return had;
    const sprint = had.record;
    if (sprint.status !== 'in-review' && sprint.status !== 'building') {
      return no(`sprint ${number} is ${sprint.status}, and a fix story goes only into a sprint in review or building`, 'sprint-shut');
    }
    const taken = sprint.status === 'in-review' && merged ? merged(sprint) : null;
    if (taken) return taken;
    for (const id of sprint.stories) {
      const got = readStory(agile, id);
      if (got.ok === false) return no(`sprint ${number} lists ${id}, which doesn't read valid: ${got.detail}`, 'invalid-record');
    }
    // the other sprints must read, as a story joining one does, and none may list an ID a story takes: nextStoryId reads story files only
    const read = otherSprints(agile, Number(number));
    if (read.ok === false) return read;
    const first = storyIdNumber(nextStoryId(agile)) ?? 1;
    const ids = entries.map((_, i) => storyId(first + i));
    for (const id of ids) {
      const held = read.others.find((o) => o.status !== 'closed' && o.stories.includes(id));
      if (held) return no(`${id} is already in sprint ${held.number}, which isn't closed`, 'story-taken');
    }
    const records = [];
    for (const [i, e] of entries.entries()) {
      /** @param {Refused} r @returns {Refused} */
      const at = (r) => (set ? { ...r, detail: `story ${i + 1}: ${r.detail}` } : r);
      const builds_on = e.builds_on.map((/** @type {unknown} */ b) => (typeof b === 'number' ? ids[b - 1] : b));
      // only a place (checked earlier by `cutProblem`) links inside the set: a string naming an ID this call allocates, a later story or the story itself, is read as any other ID and finds no record
      const placed = e.builds_on.filter((/** @type {unknown} */ b) => typeof b === 'number').map((/** @type {number} */ b) => ids[b - 1]);
      const rec = { id: ids[i], delivers: e.delivers, acceptance: e.acceptance, files: e.files, builds_on,
        epic: '', size: e.size ?? '', item: '', plan: e.plan ?? '', result: e.result ?? '', status: 'ready', ...freshBuild(), requirements: e.requirements ?? [] };
      // the conditions a move to ready puts on a story, which also hold its builds-on links; an earlier place of the set has no record yet, so only the links already on disk are read
      const unrefined = refinedRefusal(agile, { ...rec, builds_on: builds_on.filter((/** @type {string} */ b) => !placed.includes(b)) });
      if (unrefined) return at(unrefined);
      const outside = builds_on.filter((/** @type {string} */ b) => !sprint.stories.includes(b) && !placed.includes(b));
      const waiting = notDone(agile, outside);
      if (waiting.length) return at(no(`${rec.id} builds on ${waiting.join(', ')}, which ${waiting.length === 1 ? "isn't" : "aren't"} done or in sprint ${number}`, 'waiting'));
      records.push(rec);
    }
    const listed = readBacklogOrSeed(agile);
    if (listed.ok === false) return listed;
    const wrote = writeTogether(agile, [...records.map((r) => ({ path: storyRecord(agile, r.id), text: recordText(r) })),
      { path: sprintFile(agile, number), text: recordText({ ...sprint, status: 'building', review: '', stories: [...sprint.stories, ...ids] }) },
      { path: backlogFile(agile), text: recordText(removeEntries(listed.backlog, ids)) }]);
    if (wrote.ok === false) return wrote;
    const made = [];
    for (const id of ids) {
      const story = readRecord(storyRecord(agile, id), STORY_FIELDS, 'id', id);
      if (story.ok === false) return story;
      made.push(story.record);
    }
    const now = readRecord(sprintFile(agile, number), SPRINT_FIELDS, 'number', Number(number), SPRINT_FILL);
    if (now.ok === false) return now;
    return { ok: true, record: set ? made : made[0], sprint: now.record };
  });
}


/** The story moves the table allows, each state to the states it may go to (D-16). `done` is no entry's: only `recordStoryResult` writes it (D-27). The send-back arm is `moveStory`'s own rule. */
export const STORY_MOVES = Object.freeze({
  backlog: ['ready'], ready: ['in-progress'], 'in-progress': ['review'], review: ['in-progress'], done: [],
});

/**
 * The send-back arm: a story goes back to ready from any state but ready, only when the sprint the call names lists it,
 * holds the outcome `sent-back` and is still in review. A closed sprint moves nothing, so an old sprint can't reset a story
 * finished in a later one (D-08, D-16).
 * @param {string} agile @param {string} id @param {string | number | undefined} sprint
 */
export function sendBackRefusal(agile, id, sprint) {
  if (sprint === undefined) return no(`${id} can only go back to ready from a sprint that was sent back, and the call names no --sprint`, 'bad-move');
  const got = readSprint(agile, sprint);
  if (got.ok === false) return got;
  return sentBackRefusal(got.record, id);
}

/** The same rule on a sprint record already in hand, as the working file or a branch's committed copy holds it (D-10). @param {AgileRecord} rec @param {string} id */
export function sentBackRefusal(rec, id) {
  if (!rec.stories.includes(id)) return no(`sprint ${rec.number} doesn't list ${id}`, 'bad-move');
  if (rec.review !== 'sent-back') return no(`sprint ${rec.number}'s review outcome is ${rec.review === '' ? 'none' : rec.review}, not sent-back`, 'bad-move');
  if (rec.status !== 'in-review') return no(`sprint ${rec.number} is ${rec.status}, and only a sprint in review sends its stories back`, 'bad-move');
  return null;
}

/**
 * A ready story starts only from a sprint that isn't closed: a build takes its sprint's stories and no others (D-07, D-08), and a
 * story that no sprint holds is still waiting, so it stays in the backlog's order (D-12). Every sprint record is read, and one that
 * can't be read can't be ruled out, so it refuses.
 * @param {string} agile @param {string} id @returns {Refused | null}
 */
function startRefusal(agile, id) {
  for (const n of sprintNumbers(agile)) {
    const got = readSprint(agile, n);
    if (got.ok === false) return got;
    if (got.record.status !== 'closed' && got.record.stories.includes(id)) return null;
  }
  return no(`${id} isn't in a sprint that's still open, and only a sprint's build moves a story to in-progress`, 'no-sprint');
}

/**
 * Hold a story for its sprint's review (D-31): `why` is written into the record's `held` field and nothing else changes, so the story stays `ready`. Only a
 * `ready` story an open sprint lists can be held, judged as a start judges it; no other story has a build to be held from. Every check and the write run inside
 * the agile lock. `unholdStory` lifts a hold whose fix needed no split.
 * @param {string} agile @param {string} id @param {unknown} why
 * @returns {{ok: true, record: AgileRecord} | Refused}
 */
export function holdStory(agile, id, why) {
  if (!validStoryId(id)) return no(`${JSON.stringify(id)} is not a story ID like ST-1`, 'bad-id');
  if (typeof why !== 'string' || why.trim() === '') return no('the reason a story is held is empty', 'bad-reason');
  return underAgileLock(agile, () => {
    const had = readStory(agile, id);
    if (!had.ok) return had;
    if (had.record.status !== 'ready') return no(`${id} is ${had.record.status}, and only a ready story is held`, 'bad-move');
    const unheld = startRefusal(agile, id);
    if (unheld) return unheld;
    writeRecord(storyRecord(agile, id), { ...had.record, held: why });
    return readStory(agile, id);
  });
}

/**
 * Lift a story's hold once what held it is fixed without a split, such as a file `story edit` added to its `files`: `held` is emptied and nothing else changes,
 * in an open sprint or after a send-back alike. A story that isn't held is refused. The check and the write run inside the agile lock.
 * @param {string} agile @param {string} id
 * @returns {{ok: true, record: AgileRecord} | Refused}
 */
export function unholdStory(agile, id) {
  if (!validStoryId(id)) return no(`${JSON.stringify(id)} is not a story ID like ST-1`, 'bad-id');
  return underAgileLock(agile, () => {
    const had = readStory(agile, id);
    if (!had.ok) return had;
    if (had.record.held === '') return no(`${id} isn't held`, 'not-held');
    writeRecord(storyRecord(agile, id), { ...had.record, held: '' });
    return readStory(agile, id);
  });
}

/** The stories in `ids` that don't read `done`, each with why. @param {string} agile @param {string[]} ids */
export function notDone(agile, ids) {
  const out = [];
  for (const id of ids) {
    const got = readStory(agile, id);
    if (got.ok === false) out.push(`${id} (${got.reason === 'no-record' ? 'no record' : got.detail})`);
    else if (got.record.status !== 'done') out.push(`${id} (${got.record.status})`);
  }
  return out;
}

/**
 * The stories that keep a sprint from its review (D-14), and the one rule `step` and the move to in-review both read. A story doesn't block when it is done,
 * held while ready or in progress, or ready and dependent on a held story through other ready stories. An unheld build in progress and a story in review always block.
 * @param {string} agile @param {string[]} ids a sprint's stories @returns {{ok: true, blocking: string[]} | Refused}
 */
export function reviewBlockers(agile, ids) {
  /** @type {AgileRecord[]} */
  const records = [];
  for (const id of ids) {
    const got = readStory(agile, id);
    if (got.ok === false) return got;
    records.push(got.record);
  }
  const open = records.filter((r) => r.status !== 'done');
  const heldIds = new Set(open.filter((r) => (r.status === 'ready' || r.status === 'in-progress') && r.held !== '').map((r) => r.id));
  for (let grew = true; grew;) {
    grew = false;
    for (const r of open) {
      if (r.status !== 'ready' || heldIds.has(r.id) || !r.builds_on.some((/** @type {string} */ b) => heldIds.has(b))) continue;
      heldIds.add(r.id);
      grew = true;
    }
  }
  const blocking = open.filter((r) => !heldIds.has(r.id)).map((r) => `${r.id} (${r.status})`);
  return { ok: true, blocking };
}

/**
 * One status move of one story. It reads, checks and writes inside the agile lock (D-23), so two moves can't both act on the
 * state they both read. A story that doesn't read valid, or a sprint the call names that doesn't, refuses and writes nothing.
 * @param {string} agile @param {string} id @param {string} to @param {string | number} [sprint]
 */
export function moveStory(agile, id, to, sprint) {
  if (!validStoryId(id)) return no(`${JSON.stringify(id)} is not a story ID like ST-1`, 'bad-id');
  if (!STORY_STATUSES.includes(to)) return no(`${JSON.stringify(to)} is not a story status: ${STORY_STATUSES.join(', ')}`, 'bad-move');
  if (to === 'done') {
    return { ...no(`${id} can't be moved to done: no story move reaches it`, 'bad-move'),
      hint: 'a story is done when the verifier\'s result has every acceptance line passed, so run agile.mjs story result --id and --payload with that file; nothing was written' };
  }
  return underAgileLock(agile, () => {
    const had = readStory(agile, id);
    if (!had.ok) return had;
    const from = had.record.status;
    if (from === to) return no(`${id} is already ${to}`, 'bad-move');
    const sentBack = !STORY_MOVES[from].includes(to);
    if (sentBack) {
      if (to !== 'ready') return no(`${id} can't go from ${from} to ${to}; from ${from} it can go to ${STORY_MOVES[from].join(', ') || 'nowhere'}`, 'bad-move');
      const refused = sendBackRefusal(agile, id, sprint);
      if (refused) return refused;
    }
    if (from === 'backlog' && to === 'ready') {
      const unrefined = refinedRefusal(agile, had.record);
      if (unrefined) return unrefined;
    }
    if (to === 'in-progress') {
      if (from === 'ready') {
        const unheld = startRefusal(agile, id);
        if (unheld) return unheld;
      }
      const waiting = notDone(agile, had.record.builds_on);
      if (waiting.length) return no(`${id} builds on ${waiting.join(', ')}, which ${waiting.length === 1 ? "isn't" : "aren't"} done`, 'waiting');
    }
    const moved = { ...had.record, status: to };
    // a ready story holding a range is one an older send-back left with its build; the record doesn't name the sprint, so the build is dropped as the next one starts
    if (from === 'ready' && to === 'in-progress' && (had.record.range.length || had.record.no_commit)) Object.assign(moved, { range: noRanges(), no_commit: false, result: '' });
    if (sentBack) {
      // the build goes into the record's `went_back` under this sprint, and the story starts its next build with none (D-06)
      const { range, no_commit, result } = had.record;
      Object.assign(moved, { range: noRanges(), no_commit: false, result: '', planned: false, went_back: [...had.record.went_back, { sprint: Number(sprint), range, no_commit, result }] });
      // the story was committed from the top of the order, so it goes back there unless the order lists it already (D-12)
      const listed = readBacklogOrSeed(agile);
      if (listed.ok === false) return listed;
      const back = listed.backlog.order.includes(id) ? listed.backlog : prependEntry(listed.backlog, id);
      const wrote = writeTogether(agile, [{ path: storyRecord(agile, id), text: recordText(moved) }, { path: backlogFile(agile), text: recordText(back) }]);
      if (wrote.ok === false) return wrote;
    } else writeRecord(storyRecord(agile, id), moved);
    const now = readStory(agile, id);
    return now.ok ? { ...now, before: from } : now;
  });
}

/**
 * A going-back story that is already ready (a held one, or one that never started) returns to the top of the backlog's order, by the rule moveStory's send-back arm
 * uses: the sprint the call names lists it, is in review and holds the outcome sent-back. Its record isn't written, so a held reason stays as it was (D-12), and a story
 * the order already lists is left where it is, so a finish run again puts nothing twice. Only the script writes the backlog (D-04).
 * @param {string} agile @param {string} id @param {string | number} sprint
 */
export function putBackStory(agile, id, sprint) {
  return underAgileLock(agile, () => {
    const had = readStory(agile, id);
    if (!had.ok) return had;
    if (had.record.status !== 'ready') return no(`${id} is ${had.record.status}, and only a ready story is put back in the order`, 'bad-move');
    const refused = sendBackRefusal(agile, id, sprint);
    if (refused) return refused;
    const listed = readBacklogOrSeed(agile);
    if (listed.ok === false) return listed;
    if (!listed.backlog.order.includes(id)) {
      const wrote = writeTogether(agile, [{ path: backlogFile(agile), text: recordText(prependEntry(listed.backlog, id)) }]);
      if (wrote.ok === false) return wrote;
    }
    return readStory(agile, id);
  });
}


/**
 * The git reads a story's result call needs, handed in so this file runs no git child. `past` answers the commits a `built` holds past the story's last, each
 * `plain` when its own tree adds no product content (a merge's resolution or an agile-folder commit), and `line` the commits a range's first-parent line holds, and `merges` the ones of them with two parents.
 * @typedef {{past: (what: {last: string, built: string}) => any, line: (range: {first: string, last: string}) => any}} ResultGit
 */

/**
 * Null when every commit between the story's last commit and `built` is a plain one or one a closed range of a story of the sprint holds, else the refusal. A commit
 * made past the build that no story's range holds would be ruled on and then left out of the landing, so the first one is named.
 * @param {string} agile @param {string} id @param {{last: string, built: string, stale: string}} what @param {ResultGit} git
 * @returns {Refused | null}
 */
function pastBuild(agile, id, { last, built, stale }, git) {
  const got = git.past({ last, built });
  if (got.ok === false) return got;
  if (!got.holds) return no(stale, 'bad-result');
  const loose = /** @type {{id: string, plain: boolean}[]} */ (got.commits).filter((c) => !c.plain);
  if (loose.length === 0) return null;
  const sprint = openSprintOf(agile, id);
  if (sprint.ok === false) return no(sprint.detail, 'bad-result');
  const held = new Set();
  for (const other of sprint.record.stories) {
    const theirs = readStory(agile, other);
    if (theirs.ok === false) return no(`sprint ${sprint.record.number} lists ${other}, which doesn't read valid: ${theirs.detail}`, 'invalid-record');
    // a clone's commits are no commits of this repository, and a sha read in the wrong one is a git failure
    for (const r of theirs.record.range) {
      if (r.last === '' || r.repo !== undefined) continue;
      const line = git.line(r);
      if (line.ok === false) return line;
      // a merge on a range's line is held by no landing: its pick drops merges, so a ruling over one covers a commit the landing leaves out
      for (const c of line.ids.slice(0, -1)) if (!line.merges.includes(c)) held.add(c);
    }
  }
  const stray = loose.find((c) => !held.has(c.id));
  return stray ? no(`${stray.id.slice(0, 10)} sits past ${id}'s build at ${last.slice(0, 10)} and no story's range holds it, so a ruling at ${built.slice(0, 10)} would cover a commit the landing never takes`, 'bad-result') : null;
}

/**
 * A verifier's result for a story in review (D-11, D-27): the one writer of `result`, and with `moveStory` unable to reach `done` (D-27) the only call that
 * moves a story there. `input` is `{lines: [{line, ruling, showed}]}`, one entry for each acceptance line in the record's order. Every check and the one write run
 * inside the agile lock, so two calls for one story can't both land. The story goes to `done` when every ruling is pass and back to `in-progress` when any is fail.
 * A `built` past the story's last commit is taken when `git` (handed in, since this file runs no git child) finds every commit between them accounted for: see `pastBuild`.
 * @param {string} agile @param {string} id @param {unknown} input @param {ResultGit} [git]
 * @returns {{ok: true, record: AgileRecord, before?: string, failed?: number[]} | Refused}
 */
export function recordStoryResult(agile, id, input, git) {
  if (!validStoryId(id)) return no(`${JSON.stringify(id)} is not a story ID like ST-1`, 'bad-id');
  const bad = (/** @type {string} */ detail) => no(detail, 'bad-result');
  return underAgileLock(agile, () => {
    const had = readStory(agile, id);
    if (!had.ok) return had;
    const rec = had.record;
    if (rec.status !== 'review') return no(`${id} is ${rec.status}, and only a story in review takes a verifier's result`, 'bad-move');
    const tail = rec.range[rec.range.length - 1];
    if (tail && tail.last === '') return no(`${id}'s last commit range is still open, so a build dispatched for it hasn't come back`, 'range-open');
    // the build is the project's own: a clone's entry holds commits this repository doesn't have
    const last = rec.range.findLast((/** @type {{repo?: string}} */ r) => r.repo === undefined);
    const given = /** @type {AgileRecord} */ (input);
    if (!plain(given) || !onlyKeys(given, ['built', 'lines']) || typeof given.built !== 'string' || !Array.isArray(given.lines)) return bad('the result is not one JSON object holding built, the commit the story was built to, and a lines list');
    const built = last ? last.last : '';
    if (given.built !== built) {
      const stale = `the result was written for ${given.built === '' ? 'no commit' : `the build ending at ${given.built.slice(0, 10)}`}, and ${id}'s last build ends at ${built === '' ? 'no commit' : built.slice(0, 10)}, so it is not this build's result`;
      const refused = built === '' || given.built === '' || !git ? bad(stale) : pastBuild(agile, id, { last: built, built: given.built, stale }, git);
      if (refused) return refused;
    }
    const lines = /** @type {AgileRecord[]} */ (given.lines);
    const entries = lines.filter((e) => plain(e) && onlyKeys(e, ['line', 'ruling', 'showed']) && typeof e.line === 'string' && typeof e.showed === 'string' && e.showed.trim() !== '');
    if (entries.length !== lines.length) return bad('an entry is not {line, ruling, showed} with the line and what the check showed as text, the second not empty');
    if (!rec.acceptance.length) return bad(`${id} has no acceptance line to rule on`);
    if (lines.length !== rec.acceptance.length) return bad(`the result holds ${lines.length} entries and ${id} has ${rec.acceptance.length} acceptance lines`);
    const got = /** @type {{line: string, ruling: unknown, showed: string}[]} */ (entries);
    const moved = got.findIndex((e, i) => e.line !== rec.acceptance[i]);
    if (moved >= 0) return bad(`entry ${moved + 1} does not carry acceptance line ${moved + 1} as the record has it now, so the ruling is not on this line`);
    const odd = got.findIndex((e) => e.ruling !== 'pass' && e.ruling !== 'fail');
    if (odd >= 0) return bad(`entry ${odd + 1} rules ${JSON.stringify(got[odd].ruling)}, and a ruling is pass or fail`);
    const flat = (/** @type {string} */ s) => s.replace(/\s+/g, ' ').trim();
    const failed = got.flatMap((e, i) => (e.ruling === 'fail' ? [i + 1] : []));
    const result = got.map((e, i) => `${i + 1}. ${e.ruling}: ${flat(e.line)} - ${flat(e.showed)}`).join('\n');
    const held = failed.length && /^\d+\. fail:/m.test(rec.result) ? `failed its check twice: lines ${failed.join(', ')}` : rec.held;
    writeRecord(storyRecord(agile, id), { ...rec, result, held, status: failed.length ? 'in-progress' : 'done' });
    const now = readStory(agile, id);
    return now.ok ? { ...now, before: 'review', failed } : now;
  });
}

/** The sprint moves the table allows: planned, building and in review, and a sprint in review can go back to building (D-08). */
export const SPRINT_MOVES = Object.freeze({
  planned: ['building'], building: ['in-review'], 'in-review': ['building', 'closed'], closed: [],
});

/** D-18's close guards: an outcome recorded, a retrospective file there, and with `accepted` every story done. @param {string} agile @param {any} sprint */
function closeRefusal(agile, sprint) {
  const n = sprint.number;
  if (sprint.review === '') return no(`sprint ${n} has no acceptance or send-back recorded, so it can't close`, 'not-reviewed');
  const retro = sprintRetroFile(agile, n);
  let plain = false;
  try { plain = lstatSync(retro).isFile(); } catch {  }
  if (!plain) return no(`sprint ${n} has no retrospective at ${retro}, so it can't close`, 'no-retro');
  if (sprint.review === 'accepted') {
    const waiting = notDone(agile, sprint.stories);
    if (waiting.length) return no(`sprint ${n} is accepted but ${waiting.join(', ')} ${waiting.length === 1 ? "isn't" : "aren't"} done`, 'not-done');
  }
  return null;
}

/**
 * One status move of one sprint, read, checked and written inside the agile lock (D-23). A sprint, or one of its stories, that
 * doesn't read valid refuses and writes nothing.
 * @param {string} agile @param {string | number} number @param {string} to
 */
export function moveSprint(agile, number, to) {
  if (!validSprintNumber(number)) return no(`${JSON.stringify(number)} is not a sprint number like 1`, 'bad-id');
  if (!SPRINT_STATUSES.includes(to)) return no(`${JSON.stringify(to)} is not a sprint status: ${SPRINT_STATUSES.join(', ')}`, 'bad-move');
  return underAgileLock(agile, () => {
    const had = readSprint(agile, number);
    if (!had.ok) return had;
    const rec = had.record;
    const from = rec.status;
    if (from === to) return no(`sprint ${number} is already ${to}`, 'bad-move');
    if (!SPRINT_MOVES[from].includes(to)) return no(`sprint ${number} can't go from ${from} to ${to}; from ${from} it can go to ${SPRINT_MOVES[from].join(', ') || 'nowhere'}`, 'bad-move');
    for (const id of rec.stories) {
      const got = readStory(agile, id);
      if (got.ok === false) return no(`sprint ${number} lists ${id}, which doesn't read valid: ${got.detail}`, 'invalid-record');
    }
    if (to === 'in-review') {
      const waiting = reviewBlockers(agile, rec.stories);
      if (waiting.ok === false) return waiting;
      if (waiting.blocking.length) return no(`sprint ${number} can't go to in-review while ${waiting.blocking.join(', ')} ${waiting.blocking.length === 1 ? "isn't" : "aren't"} done`, 'not-done');
    }
    if (to === 'closed') {
      const refused = closeRefusal(agile, rec);
      if (refused) return refused;
    }
    // back to building starts a new round: the earlier round's outcome must not carry into the next review
    writeRecord(sprintFile(agile, number), { ...rec, status: to, ...(to === 'building' ? { review: '' } : {}) });
    const now = readSprint(agile, number);
    return now.ok ? { ...now, before: from } : now;
  });
}

/**
 * The review's outcome for one sprint (D-18), read, checked and written inside the agile lock: `accepted` or `sent-back`, on a sprint that is in review.
 * Accepting is refused while a story the sprint lists isn't done (D-14). Only `review` changes, over whatever it held, and the sprint doesn't move.
 * @param {string} agile @param {string | number} number @param {string} to
 */
export function recordSprintOutcome(agile, number, to) {
  if (!validSprintNumber(number)) return no(`${JSON.stringify(number)} is not a sprint number like 1`, 'bad-id');
  if (to === '' || !SPRINT_REVIEWS.includes(to)) return no(`${JSON.stringify(to)} is not an outcome: ${SPRINT_REVIEWS.filter(Boolean).join(', ')}`, 'bad-outcome');
  return underAgileLock(agile, () => {
    const had = readSprint(agile, number);
    if (!had.ok) return had;
    const rec = had.record;
    if (rec.status !== 'in-review') return no(`sprint ${number} is ${rec.status}, and only a sprint in review takes an outcome`, 'sprint-status');
    if (to === 'accepted') {
      const open = notDone(agile, rec.stories);
      if (open.length) return no(`sprint ${number} can't be accepted while ${open.join(', ')} ${open.length === 1 ? "isn't" : "aren't"} done`, 'not-done');
    }
    writeRecord(sprintFile(agile, number), { ...rec, review: to });
    return readSprint(agile, number);
  });
}


/**
 * A planned or building sprint's branch (D-15), under the agile lock. `step` gets the branch name the record holds, '' when none, and
 * answers the branch to hold or a refusal; the git work lives in `step`, so this file runs no git child. A record that already names
 * that branch is left as it is, and any other is written with it, except when `step` answers `keep`: the branch is the sprint's own (D-26),
 * the answer names it and nothing is written, because the build's switch to it brings the record that names it.
 * @param {string} agile @param {string | number} number
 * @param {(recorded: string) => {ok: true, branch: string, created: boolean, keep?: boolean} | Refused} step
 * @returns {{ok: true, record: AgileRecord, created?: boolean} | Refused}
 */
export function recordSprintBranch(agile, number, step) {
  if (!validSprintNumber(number)) return no(`${JSON.stringify(number)} is not a sprint number like 1`, 'bad-id');
  return underAgileLock(agile, () => {
    const had = readSprint(agile, number);
    if (!had.ok) return had;
    const rec = had.record;
    if (rec.status !== 'planned' && rec.status !== 'building') {
      return { ...no(`sprint ${number} is ${rec.status}, and only a planned or building sprint gets a branch`, 'sprint-status'),
        hint: 'a sprint past its build has no first build ahead of it; nothing was written' };
    }
    const got = step(rec.branch);
    if (got.ok === false) return got;
    if (rec.branch === got.branch) return { ok: true, record: rec, created: false };
    if (got.keep) return { ok: true, record: { ...rec, branch: got.branch }, created: false };
    writeRecord(sprintFile(agile, number), { ...rec, branch: got.branch });
    const now = readSprint(agile, number);
    return now.ok ? { ...now, created: got.created } : now;
  });
}


/**
 * The sprint record a committed copy holds, or null when the text is not a valid record of sprint `number` (D-26, D-10). It reads text only:
 * the caller reads the copy through git, since this file runs no git child.
 * @param {string} text @param {string | number} number @returns {AgileRecord | null}
 */
export function copyOf(text, number) {
  return copyRead(text, number).record ?? null;
}

/**
 * `copyOf` that says what is wrong when the text is not a valid record of sprint `number`.
 * @param {string} text @param {string | number} number @returns {{record: AgileRecord, problem?: undefined} | {record?: undefined, problem: string}}
 */
export function copyRead(text, number) {
  let rec;
  try { rec = JSON.parse(text); } catch (e) { return { problem: `isn't JSON: ${/** @type {any} */ (e)?.message}` }; }
  if (!plain(rec)) return { problem: 'is not a JSON object' };
  const whole = { ...SPRINT_FILL, ...rec };
  const bad = recordProblem(whole, SPRINT_FIELDS);
  if (bad !== null) return { problem: `isn't a valid sprint record: ${bad}` };
  return whole.number === Number(number) ? { record: whole } : { problem: `is sprint ${whole.number}'s record, not sprint ${number}'s` };
}

/** The branch a committed copy of sprint `number`'s record names, or null when the text is not a valid record of that sprint. @param {string} text @param {string | number} number @returns {string | null} */
export function copyBranchOf(text, number) {
  return copyOf(text, number)?.branch ?? null;
}

/**
 * The story record a committed copy holds, read as `readStory` reads the working file, or null when the text is not a valid record of story `id` (D-10).
 * @param {string} text @param {string} id @returns {AgileRecord | null}
 */
export function copyStoryOf(text, id) {
  let rec;
  try { rec = JSON.parse(text); } catch { return null; }
  if (!plain(rec)) return null;
  const whole = { ...STORY_FILL, ...rec };
  legacyRange(whole);
  return recordProblem(whole, STORY_FIELDS) === null && whole.id === id ? whole : null;
}

/** Whether a backlog text holds an item ID the base's text doesn't; a text that doesn't parse holds none, and the combine's own read refuses it where it matters. @param {string | null} base @param {string} text */
function addsItem(base, text) {
  try {
    const had = new Set(base === null ? [] : JSON.parse(base).items.map((/** @type {{id: string}} */ it) => it.id));
    return JSON.parse(text).items.some((/** @type {{id: string}} */ it) => !had.has(it.id));
  } catch { return false; }
}

/**
 * D-32: the backlog three commits hold, combined when both branches changed it since the first. The texts are what the commits hold (null for no file, read as an empty
 * backlog); `labels` say which commit each came from, for a refusal that names the commit and the file. With one branch having changed it, `text` is null and nothing is
 * read. This file runs no git child: the caller reads the commits.
 * @param {{base: string | null, release: string | null, sprint: string | null}} texts @param {string} file @param {{base: string, release: string, sprint: string}} labels
 * @returns {{ok: true, text: string | null, renumbered: {from: string, to: string}[]} | Refused}
 */
export function combineCopies(texts, file, labels) {
  const { base, release, sprint } = texts;
  if (release === base || sprint === base) return { ok: true, text: null, renumbered: [] };
  // the same bytes on both sides settle nothing, unless both captured under one next number: that is two items, and only the combine renumbers one (D-32)
  if (release === sprint && !addsItem(base, release)) return { ok: true, text: null, renumbered: [] };
  const read = (/** @type {'base' | 'release' | 'sprint'} */ which) => {
    const text = texts[which];
    if (text === null) return { backlog: { order: [], items: [] } };
    let rec;
    try { rec = fillItems(JSON.parse(text)); } catch (e) { return { refusal: no(`${file} at ${labels[which]} isn't JSON: ${/** @type {any} */ (e)?.message}`, 'invalid-record') }; }
    const bad = backlogProblem(rec);
    return bad ? { refusal: no(`${file} at ${labels[which]} ${bad}`, 'invalid-record') } : { backlog: rec };
  };
  const [b, r, s] = [read('base'), read('release'), read('sprint')];
  for (const got of [b, r, s]) if (got.refusal) return got.refusal;
  const done = combineBacklogs(b.backlog, r.backlog, s.backlog);
  return done.ok === false ? done : { ok: true, text: recordText(done.backlog), renumbered: done.renumbered };
}

/** Whether a path from the agile folder is a story's record, a sprint's record, or neither. @param {string} agile @param {string} path @returns {'story' | 'sprint' | null} */
export function recordKind(agile, path) {
  const at = resolve(agile, path);
  if (dirname(at) === resolve(storiesDir(agile)) && storyIdOfFile(basename(at)) !== null) return 'story';
  return basename(at) === 'sprint.json' && dirname(dirname(at)) === resolve(sprintsDir(agile)) && validSprintNumber(basename(dirname(at))) ? 'sprint' : null;
}

/**
 * A story's or a sprint's record text, with an item the combine renumbered named by its new number: a story's `item`, and the `item` of a sprint's `done_when` entry.
 * Any other path, or a record naming none of them, comes back as it was, byte for byte. @param {string} agile @param {string} path from the agile folder
 * @param {string} text @param {{from: string, to: string}[]} renumbered
 */
export function followRenumbering(agile, path, text, renumbered) {
  const kind = recordKind(agile, path);
  if (renumbered.length === 0 || kind === null) return text;
  const [story, sprint] = [kind === 'story', kind === 'sprint'];
  const to = new Map(renumbered.map((r) => [r.from, r.to]));
  let rec;
  try { rec = JSON.parse(text); } catch { return text; }
  if (!plain(rec)) return text;
  let changed = false;
  if (story && to.has(rec.item)) { rec = { ...rec, item: to.get(rec.item) }; changed = true; }
  if (sprint && Array.isArray(rec.done_when)) {
    const entries = rec.done_when.map((/** @type {any} */ e) => (plain(e) && to.has(e.item) ? { ...e, item: to.get(e.item) } : e));
    if (entries.some((/** @type {unknown} */ e, /** @type {number} */ i) => e !== rec.done_when[i])) { rec = { ...rec, done_when: entries }; changed = true; }
  }
  return changed ? recordText(rec) : text;
}

/**
 * What a send-back's landing carries onto the release branch (D-30): each file's whole text as the sprint's branch holds it, and each file the branch no
 * longer holds removed. `files` are paths relative to the agile folder; the removals go first, then the files that aren't records (notes, review records) one by one, then the records as one journal, all under the agile lock.
 * A path that is the landing's working file or the redo journal is refused, since those are the script's own and never a branch's to bring.
 * @param {string} agile @param {{path: string, text: string | null}[]} files @returns {{ok: true} | Refused}
 */
export function carryFiles(agile, files) {
  const own = carryReserved(files);
  if (own) return own;
  return underAgileLock(agile, () => {
    // removals first: a file the sprint turned into a folder of the same name has to be gone before the folder's files can be written
    for (const f of files.filter((x) => x.text === null)) {
      const link = linkInside(agile, f.path);
      if (link) return no(`${f.path} sits under ${link}, which is a link, so it was not removed`, 'invalid-record');
      // a finish run again finds the file already gone, or the folder the sprint made in its place
      try {
        if (lstatSync(join(agile, f.path)).isDirectory() && files.some((w) => w.text !== null && w.path.startsWith(`${f.path}/`))) continue;
        unlinkFile(join(agile, f.path));
      } catch (e) {
        const code = /** @type {any} */ (e)?.code;
        if (code !== 'ENOENT' && code !== 'ENOTDIR') return no(`${f.path} could not be removed: ${/** @type {any} */ (e)?.message}`, 'invalid-record');
      }
    }
    const writes = files.filter((f) => f.text !== null).map((f) => ({ path: f.path, text: /** @type {string} */ (f.text) }));
    // a folder the sprint turned into a file of the same name is left empty by the removals, and the file can't go where it stands
    for (const w of writes) emptyFolder(join(agile, w.path));
    // the records are checked as the journal checks them before anything lands, so a bad one refuses the whole carry
    const records = writes.filter((w) => isRecordPath(w.path));
    const bad = journalProblem(agile, { writes: records });
    if (bad) return no(`the writes ${bad}`, 'invalid-journal');
    // what isn't a record, notes and review files, goes straight in: no journal may name it
    for (const w of writes.filter((x) => !isRecordPath(x.path))) {
      const refused = writeNote(agile, w);
      if (refused) return refused;
    }
    if (records.length) {
      const wrote = writeTogether(agile, records.map((w) => ({ path: join(agile, w.path), text: w.text })));
      if (wrote.ok === false) return wrote;
    }
    return { ok: /** @type {const} */ (true) };
  });
}

/**
 * One carried file that is no record, written whole outside the journal: refused through a link or a folder that really lies outside the agile folder, and a file system that refuses it is a refusal, not a throw.
 * @param {string} agile @param {{path: string, text: string}} w @returns {Refused | null}
 */
function writeNote(agile, w) {
  const shown = JSON.stringify(w.path);
  if (!insideAgile(agile, w.path)) return no(`the sprint's branch holds ${shown}, which is not a path inside the agile folder`, 'carry-unwritable');
  const twin = caseVariantOf(agile, w.path);
  if (twin) return no(`the sprint's branch holds ${shown}, which differs from ${twin} only in letter case, so the carry can't write it`, 'carry-unwritable');
  const link = linkInside(agile, w.path);
  if (link) return no(`${shown} sits under ${link}, which is a link, so it was not written`, 'invalid-record');
  try {
    makeDir(dirname(join(agile, w.path)));
    const outside = realOutside(agile, w.path);
    if (outside) return no(`${shown} would land in ${outside}, outside the agile folder, so it was not written`, 'invalid-record');
    atomicWrite(join(agile, w.path), w.text);
  } catch (e) {
    return no(`${shown} could not be written: ${/** @type {any} */ (e)?.message}`, 'invalid-record');
  }
  return null;
}

/** `at` is a folder holding nothing but folders, however deep. @param {string} at @returns {boolean} */
function onlyFolders(at) {
  try { return lstatSync(at).isDirectory() && readdirSync(at).every((name) => onlyFolders(join(at, name))); } catch { return false; }
}

/** The folder at `at` removed when it holds no file; a file or a link under it, or no folder, leaves it, and the write refuses it by name. @param {string} at */
function emptyFolder(at) {
  if (!onlyFolders(at)) return;
  try { removeTree(at); } catch { /* it stays, and the write refuses it */ }
}

/**
 * The refusal, before the merge, for a carry that a file or folder in the release branch's working tree stands in the way of, or null: a file where a folder is
 * needed, a folder where a file goes, or a folder where a file is removed that the carry writes nothing under. What the carry itself removes first is not in the way.
 * @param {string} agile @param {{path: string, text: string | null}[]} files @returns {Refused | null}
 */
export function carryBlocked(agile, files) {
  const gone = new Set(files.filter((f) => f.text === null).map((f) => resolve(agile, f.path)));
  /** @type {(at: string) => boolean} */
  const cleared = (at) => {
    let st;
    try { st = lstatSync(at); } catch { return false; }
    if (!st.isDirectory()) return gone.has(at);
    try { return readdirSync(at).every((name) => cleared(join(at, name))); } catch { return false; }
  };
  const stuck = new Set();
  for (const f of files) {
    if (f.text === null) {
      try { if (lstatSync(join(agile, f.path)).isDirectory() && !files.some((w) => w.text !== null && w.path.startsWith(`${f.path}/`))) stuck.add(f.path); } catch { /* not there */ }
      continue;
    }
    const at = blockedBy(agile, f.path);
    if (at !== null && !cleared(resolve(at))) stuck.add(relative(resolve(agile), resolve(at)).split(sep).join('/'));
  }
  if (stuck.size === 0) return null;
  const list = [...stuck].join(', ');
  return { ...no(`${list} in the release branch's working tree stands where the sprint's branch has a file or a folder, so the carry can't write it`, 'carry-blocked'),
    files: [...stuck], hint: 'move what stands there out of the way, then re-run; nothing was merged' };
}

/**
 * The refusal, before the merge, for a carry whose texts the journal would refuse once they are written: a story or the backlog that isn't valid, or a
 * name that differs from a record's only in letter case. Null when every write passes. The gate asks it so a refusal is never made after the merge.
 * @param {string} agile @param {{path: string, text: string | null}[]} files @returns {Refused | null}
 */
export function carryUnwritable(agile, files) {
  for (const f of files) {
    if (f.text === null) continue;
    const said = contentProblem(agile, { path: f.path, text: f.text });
    if (said) return no(`the sprint's branch ${said}, so the carry can't write it`, 'carry-unwritable');
  }
  return null;
}

/** Whether a path segment is one git itself refuses as `.git` (its `is_ntfs_dotgit`): `.git` or `git~1` after the HFS+ ignorable characters are dropped and case is folded, then any dots and spaces, then the end or a `:` that opens an NTFS stream. @param {string} seg */
function gitSegment(seg) {
  const bare = seg.replace(/[\u200c-\u200f\u202a-\u202e\u206a-\u206f\ufeff]/g, '').toLowerCase();
  return /^(\.git|git~1)[. ]*(:|$)/.test(bare);
}

/**
 * The refusal for a carry that names the landing's working file, the redo journal or a path with a `.git` segment in any spelling git refuses, or null. The gate asks it before the merge, so the refusal is never made after one.
 * @param {{path: string}[]} files @returns {Refused | null}
 */
export function carryReserved(files) {
  const own = files.filter((f) => /^sprints\/[^/]+\/landing\.json(\/|$)/i.test(f.path) || /^pending\.json(\/|$)/i.test(f.path)).map((f) => f.path);
  const dotGit = files.filter((f) => f.path.split(/[\\/]/).some(gitSegment)).map((f) => f.path);
  if (own.length === 0 && dotGit.length === 0) return null;
  const said = [];
  if (own.length) said.push(`the sprint's branch holds ${own.join(', ')}, which the script keeps for itself`);
  if (dotGit.length) said.push(`the sprint's branch holds ${dotGit.join(', ')}, and a .git folder is never carried`);
  return { ...no(said.join('; '), 'carry-reserved'), hint: 'the landing never carries those; nothing was merged' };
}

/**
 * The git reads a story's range call needs, handed in so this file runs no git child. `tip` answers `{ok, sha}` for a branch (`sha` null when there is none),
 * `commit` the full ID a value names, `read` the landing's own read of a range against the branch's tip, `line` the commits a range's first-parent line holds,
 * and `subjects` the commits the landing would pick for a range, each with its subject.
 * A read that can't be made answers `{ok: false, why}` for the caller's value, or a refusal for git itself.
 * @typedef {{tip: (branch: string) => any, commit: (value: string) => any, read: (tip: string, range: {first: string, last: string}) => any, line: (range: {first: string, last: string}) => any, subjects: (tip: string, range: {first: string, last: string}) => any}} StoryGit
 */

/** The sprint that isn't closed and lists the story, or the refusal. @param {string} agile @param {string} id */
function openSprintOf(agile, id) {
  for (const n of sprintNumbers(agile)) {
    const got = readSprint(agile, n);
    if (got.ok === false) return got;
    if (got.record.status !== 'closed' && got.record.stories.includes(id)) return got;
  }
  return no(`${id} isn't in a sprint that's still open, so there is no branch its commits are read against`, 'no-sprint');
}

/**
 * Record the commits made for a story (D-23, D-25, D-30, D-33), under the agile lock. The form is one of three:
 * `{start: true}` opens a range at the tip of the story's sprint branch (a clone's: the commit it has checked out), `{last}` closes the open range at that commit (only when its `first` is `expectFirst` and its `token` is `expectToken`, whichever is given), and `{first, last}` records a pair.
 * A pair extends the story's last range when its `first` is that range's `last`, and joins the list otherwise. A range the landing couldn't read is refused,
 * judged against the sprint branch's tip as passed and as stored, and a call that adds nothing new writes nothing. A call naming a nested repository (`repo`) keeps and judges
 * only that repository's entries, each stored with its `repo`, and `git` is the one the caller made for that repository: its `tip` is the commit the clone has checked out.
 * A story holds one open range for each repository, so a start is refused only against another story's open range in its own repository; the open ranges stay the list's tail.
 * The no-commit mark is set only when a close leaves the story with no closed range of any repository, and any closed range written clears it.
 * The answer is the record, and `unmarked`:
 * the commits a range it wrote took in whose subject doesn't carry the story's commit scope `{sprint}-{story ID}` (named, never refused), none when it wrote no range.
 * @param {string} agile @param {string} id @param {{start?: boolean, first?: string, last?: string, expectFirst?: string, expectToken?: string, repo?: string}} form @param {StoryGit} git
 * @returns {{ok: true, record: AgileRecord, unmarked: {id: string, subject: string}[]} | Refused}
 */
export function recordStoryRange(agile, id, form, git) {
  if (!validStoryId(id)) return no(`${JSON.stringify(id)} is not a story ID like ST-1`, 'bad-id');
  return underAgileLock(agile, () => {
    const had = readStory(agile, id);
    if (had.ok === false) return had.reason === 'no-record' ? no(`${id} has no record`, 'unknown-story') : had;
    const rec = had.record;
    // the range is what the verifier ruled on once the story is done, so no form takes a commit in after that
    if (rec.status === 'done') return { ...no(`${id} is done, and its range is the work its check ruled on`, 'story-done'), hint: 'nothing was written' };
    const sprint = openSprintOf(agile, id);
    if (sprint.ok === false) return sprint;
    const { number, branch } = sprint.record;
    if (branch === '') return { ...no(`sprint ${number} names no branch`, 'no-sprint-branch'), hint: 'run agile.mjs sprint branch --id, then re-run; nothing was written' };
    const tip = git.tip(branch);
    if (tip.ok === false) return tip;
    if (tip.sha === null) return no(`sprint ${number}'s record names the branch ${branch}, which doesn't exist`, 'branch-gone');
    /** @type {{first: string, last: string, token?: string, repo?: string}[]} */
    const list = rec.range;
    // the open range is the list's tail; the project's entries hold no `repo`, so an entry is this call's when its `repo` is the call's
    const shut = list.filter((r) => r.last !== '');
    const tail = list.filter((r) => r.last === '');
    const open = tail.find((r) => r.repo === form.repo) ?? null;
    const closed = shut.filter((r) => r.repo === form.repo);
    /** @param {string} first @param {string} last */
    const entry = (first, last) => (form.repo === undefined ? { first, last } : { first, last, repo: form.repo });
    const same = { ok: /** @type {const} */ (true), record: rec, unmarked: /** @type {{id: string, subject: string}[]} */ ([]) };
    /** @param {{first: string, last: string, token?: string, repo?: string}[]} range @param {boolean} mark */
    const write = (range, mark) => {
      writeRecord(storyRecord(agile, id), { ...rec, range, no_commit: mark });
      const now = readStory(agile, id);
      return now.ok ? { ok: /** @type {const} */ (true), record: now.record, unmarked: /** @type {{id: string, subject: string}[]} */ ([]) } : now;
    };
    /** Write the story's closed entries with a range that was added, answering the commits it holds that aren't marked as this story's. @param {{first: string, last: string, repo?: string}[]} range @param {{first: string, last: string}} added */
    const writeClosed = (range, added) => {
      const got = git.subjects(tip.sha, added);
      if ('why' in got) return no(`${id}: ${got.why}`, 'bad-range');
      if (got.ok === false) return got;
      const scope = `(${number}-${id})`;
      const wrote = write([...range, ...tail.filter((r) => r !== open)], false);
      return wrote.ok ? { ...wrote, unmarked: /** @type {{id: string, subject: string}[]} */ (got.commits).filter((c) => !c.subject.includes(scope)) } : wrote;
    };
    /** @param {string} value */
    const named = (value) => {
      const got = git.commit(value);
      return 'why' in got ? no(`${id}: ${got.why}`, 'bad-commit') : got;
    };

    if (form.start) {
      if (open) return same;
      for (const other of sprint.record.stories) {
        if (other === id) continue;
        const theirs = readStory(agile, other);
        if (theirs.ok === false) return no(`sprint ${number} lists ${other}, which doesn't read valid: ${theirs.detail}`, 'invalid-record');
        // one story's build is open at a time in each repository, so only an open range of this call's repository stops the start
        const held = theirs.record.range.find((/** @type {{last: string, repo?: string}} */ r) => r.last === '' && r.repo === form.repo);
        if (held) {
          const where = form.repo === undefined ? '' : ` in ${form.repo}`;
          // a directory with a space or a shell character reaches the suggested command as one argument
          const repoArg = form.repo === undefined ? '' : /^[\w./-]+$/.test(form.repo) ? ` --repo ${form.repo}` : ` --repo '${form.repo.replaceAll("'", "'\\''")}'`;
          return { ...no(`${other} holds an open range${where} from ${held.first} in sprint ${number}, and only one story's build is open at a time${where}`, 'range-open'),
            hint: `close ${other}'s range with story range --id ${other}${repoArg} --last <the tip> --expect-first ${held.first}${held.token ? ` --expect-token ${held.token}` : ''}, then re-run; nothing was written` };
        }
      }
      return write([...list, { first: tip.sha, last: '', token: randomBytes(8).toString('hex'), ...(form.repo === undefined ? {} : { repo: form.repo }) }], rec.no_commit);
    }

    const last = named(/** @type {string} */ (form.last));
    if (last.ok === false) return last;
    /** @type {{first: string, last: string}} */
    let pair;
    if (form.first === undefined) {
      if (!open) return same;
      // a close that names the open range it was asked about doesn't touch a newer one
      // the token tells two starts at one commit apart, which `first` alone can't, so a caller that named the first commit and no token can't close a range that has one
      const unnamed = form.expectFirst !== undefined && form.expectToken === undefined && open.token !== undefined;
      if ((form.expectFirst !== undefined && form.expectFirst !== open.first) || (form.expectToken !== undefined && form.expectToken !== open.token) || unnamed) {
        return { ...no(`${id}'s open range is the one from ${open.first}${open.token ? ` with token ${open.token}` : ''}, not the one the call asked about`, 'range-moved'), hint: 'the range was closed and opened again since it was read, so ask again; nothing was written' };
      }
      // no commit was made: the open range goes, and a story left with no range says its build made none
      if (last.sha === open.first) return write(list.filter((r) => r !== open), shut.length === 0 ? true : rec.no_commit);
      pair = { first: open.first, last: last.sha };
    } else {
      if (open) return no(`${id} holds an open range, so a pair of commits isn't recorded until it is closed`, 'range-open');
      const first = named(form.first);
      if (first.ok === false) return first;
      pair = { first: first.sha, last: last.sha };
    }

    /** @param {{first: string, last: string}} range */
    const judged = (range) => {
      const got = git.read(tip.sha, range);
      if ('why' in got) return no(`${id}: ${got.why}`, 'bad-range');
      return got.ok === false ? got : null;
    };
    const refused = judged(pair);
    if (refused) return refused;
    /** The commits a range holds past its first, on its first-parent line. @param {{first: string, last: string}} range */
    const claimed = (range) => {
      const got = git.line(range);
      return got.ok === false ? got : { ok: /** @type {const} */ (true), ids: new Set(got.ids.slice(0, -1)) };
    };
    // a call whose pair is one of the ranges, or inside one, adds nothing, wherever in the list that range sits
    let inside = closed.some((r) => r.first === pair.first && r.last === pair.last);
    for (const r of inside ? [] : closed) {
      const line = git.line(r);
      if (line.ok === false) return line;
      const [at, from] = [line.ids.indexOf(pair.last), line.ids.indexOf(pair.first)];
      if (at >= 0 && from > at) { inside = true; break; }
    }
    if (inside) return open ? write(list.filter((r) => r !== open), rec.no_commit) : same;
    // a commit lives in one range of one story: the pair may not take in any commit the story's earlier ranges or another story of the sprint already hold
    const mine = claimed(pair);
    if (mine.ok === false) return mine;
    /** @type {[string, {first: string, last: string}][]} */
    const held = closed.map((r) => [id, r]);
    for (const other of sprint.record.stories) {
      if (other === id) continue;
      const theirs = readStory(agile, other);
      if (theirs.ok === false) return no(`sprint ${number} lists ${other}, which doesn't read valid: ${theirs.detail}`, 'invalid-record');
      for (const r of theirs.record.range) if (r.last !== '' && r.repo === form.repo) held.push([other, r]);
    }
    for (const [owner, r] of held) {
      const theirs = claimed(r);
      if (theirs.ok === false) return theirs;
      const shared = [...mine.ids].find((c) => theirs.ids.has(c));
      if (shared !== undefined) {
        return no(`${id}: the range ${pair.first.slice(0, 10)}..${pair.last.slice(0, 10)} holds ${shared.slice(0, 10)}, which ${owner === id ? 'its own earlier range' : `${owner}'s range`} ${r.first.slice(0, 10)}..${r.last.slice(0, 10)} already holds`, 'range-overlap');
      }
    }
    const before = closed[closed.length - 1];
    if (before !== undefined && before.last === pair.first) {
      const stored = entry(before.first, pair.last);
      const wrong = judged(stored);
      if (wrong) return wrong;
      return writeClosed(shut.map((r) => (r === before ? stored : r)), pair);
    }
    return writeClosed([...shut, entry(pair.first, pair.last)], pair);
  });
}

/** What is wrong with a landing file across its fields, or null: a branch and its base come together, a pick's tip and a pass need a branch, and a pass is the pick's tip. @param {AgileRecord} r */
function landingProblem(r) {
  if ((r.landing_branch === '') !== (r.landing_base === '')) return 'must hold a landing branch and the commit it was made at together, or neither';
  if (r.landing_branch === '' && (r.picked_tip !== '' || r.accepted.length)) return 'holds picks but no landing branch';
  if (r.passed !== '' && r.passed !== r.picked_tip) return 'holds a pass on a commit the pick did not record';
  if (r.failure && (!r.picked_tip || r.passed)) return 'holds a suite failure without a pick or alongside a pass';
  if (r.accepted.some((/** @type {{story: string}} */ a) => r.going_back.includes(a.story))) return 'lists a story as both going back and accepted';
  return null;
}

/** What a step on a landing file answers: a refusal, or ok with the record to write and whatever else the call wants back. @typedef {{ok: boolean, record?: AgileRecord} & Record<string, any>} LandingStep */

/** A sprint's landing file, read and checked as a record is. @param {string} agile @param {string | number} n */
export function readLanding(agile, n) {
  if (!validSprintNumber(n)) return no(`${JSON.stringify(n)} is not a sprint number like 1`, 'bad-id');
  const got = readRecord(landingFile(agile, n), LANDING_FIELDS, 'sprint', Number(n), { failure: '', not_moved: [] });
  if (got.ok === false) return got;
  const bad = landingProblem(got.record);
  return bad === null ? got : no(`${landingFile(agile, n)} ${bad}`, 'invalid-record');
}

/**
 * One step on a sprint's landing file inside the agile lock: `step` gets the file's record, or null when none was made, and answers a refusal,
 * or ok with a `record` to write (omitted to write nothing) and whatever else the caller wants back. The file is the script's only write
 * for a landing, so no sprint or story record changes here.
 * @param {string} agile @param {string | number} number
 * @param {(had: AgileRecord | null) => LandingStep} step
 * @returns {LandingStep}
 */
export function updateLanding(agile, number, step) {
  if (!validSprintNumber(number)) return no(`${JSON.stringify(number)} is not a sprint number like 1`, 'bad-id');
  return underAgileLock(agile, () => {
    const had = readLanding(agile, number);
    if (had.ok === false && had.reason !== 'no-record') return had;
    const got = step(had.ok ? had.record : null);
    if (got.ok === false || got.record === undefined) return got;
    writeRecord(landingFile(agile, number), got.record);
    return got;
  });
}

/**
 * D-35: one step that drops a sprint's landing, inside the agile lock. `step` gets the file's record, or null when none was made, and `remove`, which
 * takes away the landing's working files: the suite's output first and the landing file last. `step` makes every check before it calls `remove`, so a
 * refusal leaves both files as they were. No sprint or story record changes here, and this file runs no git child.
 * @param {string} agile @param {string | number} number
 * @param {(had: AgileRecord | null, remove: () => void) => LandingStep} step
 * @returns {LandingStep}
 */
export function dropLanding(agile, number, step) {
  if (!validSprintNumber(number)) return no(`${JSON.stringify(number)} is not a sprint number like 1`, 'bad-id');
  return underAgileLock(agile, () => {
    const had = readLanding(agile, number);
    if (had.ok === false && had.reason !== 'no-record') return had;
    return step(had.ok ? had.record : null, () => {
      for (const file of [landingOutFile(agile, number), landingFile(agile, number)]) {
        try { unlinkFile(file); } catch (e) { if (/** @type {any} */ (e)?.code !== 'ENOENT') throw e; }
      }
    });
  });
}

/**
 * The stories going back (D-06): the ones named plus every story that builds on one going back, directly or through another. In ID order.
 * @param {Record<string, AgileRecord>} byId the sprint's stories @param {string[]} named
 */
export function storiesGoingBack(byId, named) {
  const back = new Set(named);
  let grew;
  do {
    grew = false;
    for (const [id, rec] of Object.entries(byId)) {
      if (!back.has(id) && rec.builds_on.some((/** @type {string} */ b) => back.has(b))) { back.add(id); grew = true; }
    }
  } while (grew);
  return [...back].sort((a, b) => Number(storyIdNumber(a)) - Number(storyIdNumber(b)));
}

/**
 * The accepted stories in build order: a story after every accepted story it builds on, and among those free to go, the one whose first range ends
 * earliest in the sprint branch's history first (ID order breaks a tie).
 * @param {string[]} accepted @param {Record<string, AgileRecord>} byId @param {Record<string, number>} rank where each story's first range ends
 */
export function buildOrder(accepted, byId, rank) {
  const left = new Set(accepted);
  /** @type {string[]} */
  const out = [];
  while (left.size) {
    const free = [...left].filter((id) => !byId[id].builds_on.some((/** @type {string} */ b) => left.has(b)));
    // a cycle can't be written, so a hand-edited one is the only way none is free, and it still ends
    const pool = free.length ? free : [...left];
    const next = pool.reduce((a, b) => (rank[b] - rank[a] || Number(storyIdNumber(b)) - Number(storyIdNumber(a))) < 0 ? b : a, pool[0]);
    out.push(next);
    left.delete(next);
  }
  return out;
}

/**
 * The user's close of an epic, the one way an epic moves from open to done (D-20). Refused while the backlog lists any of its items (D-17), while any story of the epic doesn't read
 * done, and while any story record doesn't read valid, since it can't be shown done. Read and written inside the agile lock.
 * @param {string} agile @param {string} id
 */
export function closeEpic(agile, id) {
  if (!validEpicId(id)) return no(`${JSON.stringify(id)} is not an epic ID like E-02`, 'bad-id');
  return underAgileLock(agile, () => {
    const had = readEpic(agile, id);
    if (!had.ok) return had;
    if (had.record.status === 'done') return no(`${id} is already done`, 'bad-move');
    const { records, bad } = allStories(agile);
    if (bad.length) return no(`${id} can't close while ${bad.map((b) => b.id).join(', ')} doesn't read valid: ${bad[0].detail}`, 'invalid-record');
    // an item the order still lists is uncut, and a cut one has handed its place to stories the check below waits on (D-17)
    const listed = readBacklogOrSeed(agile);
    if (listed.ok === false) return listed;
    const uncut = listed.backlog.items.filter((it) => it.epic === id && listed.backlog.order.includes(it.id)).map((it) => it.id);
    if (uncut.length) return no(`${id} can't close while the backlog still lists ${uncut.join(', ')}, which ${uncut.length === 1 ? "isn't" : "aren't"} cut into stories`, 'not-done');
    const open = [...records.values()].filter((r) => r.epic === id && r.status !== 'done').map((r) => `${r.id} (${r.status})`);
    if (open.length) return no(`${id} can't close while ${open.join(', ')} ${open.length === 1 ? "isn't" : "aren't"} done`, 'not-done');
    writeRecord(epicFile(agile, id), { ...had.record, status: 'done' });
    const now = readEpic(agile, id);
    return now.ok ? { ...now, before: 'open' } : now;
  });
}

/** Read capture names in file order for the backlog, optionally skipping closed items. @param {string} text @param {boolean} [openOnly] @returns {string[]} */
export function oldCaptureNames(text, openOnly = false) {
  const lines = normalize(text).split('\n');
  const spans = Object.values(CAPTURE_HEADINGS).map((heading) => ({ heading, ...sectionSpan(lines, heading) })).filter((s) => s.start >= 0);
  spans.sort((a, b) => a.start - b.start);
  const names = [];
  for (const { heading, start, end } of spans) {
    for (const { text: raw } of parseCaptureSnippets(lines.slice(start, end).join('\n'))) {
      const name = heading === CAPTURE_HEADINGS.note ? raw.replace(/^\d{4}-\d{2}-\d{2}\s+/, '') : raw;
      if (name !== '' && name !== 'None.' && !(openOnly && name.startsWith('[closed] '))) names.push(name);
    }
  }
  return names;
}

/**
 * Captures Cadence 4.5.0 and 4.5.1 kept in the agile folder's old capture file move into the backlog as rough items at the bottom, in file
 * order, through addItem so the IDs keep counting. The backlog is written and read back valid before the old file goes, so a crash
 * leaves a duplicate and never a loss. Runs inside the agile lock; a refusal writes nothing and removes nothing.
 * @param {string} agile @returns {Refused | null}
 */
export function moveOldCaptures(agile) {
  const old = oldCaptureFile(agile);
  let st;
  try { st = lstatSync(old); } catch (e) {
    if (/** @type {any} */ (e)?.code === 'ENOENT') return null;
    return no(`${old} can't be read, so its captures weren't moved into the backlog: ${/** @type {any} */ (e)?.message}`);
  }
  if (!st.isFile()) return no(`${old} is a link or folder, not a capture file, so its captures weren't moved into the backlog`);
  let text;
  try { text = readFileSync(old, 'utf8'); } catch (e) {
    return no(`${old} can't be read, so its captures weren't moved into the backlog: ${/** @type {any} */ (e)?.message}`);
  }
  const names = oldCaptureNames(text, true);
  // named by its first sentence with the whole capture as the outcome, as a todo carried in a switch is (BL-47)
  const items = names.map(captureItem);
  for (const [i, item] of items.entries()) {
    const wrong = recordProblem({ id: 'BL-1', ...item, epic: '', done_when: [], requirements: [], spine_decisions: [] }, ITEM_FIELDS);
    if (wrong) return no(`${old} holds a capture that can't be an item (the item ${wrong}): ${names[i]}`);
  }
  if (items.length) {
    const file = backlogFile(agile);
    const had = readBacklogOrSeed(agile);
    if (had.ok === false) return had;
    let backlog = had.backlog;
    for (const item of items) {
      const made = addItem(backlog, { ...item, epic: '', done_when: [] });
      if ('reason' in made) return made;
      backlog = made.backlog;
    }
    writeBacklog(file, backlog);
    const now = readBacklog(file);
    if (now.ok === false) return now;
  }
  try { unlinkFile(old); } catch (e) {
    return no(`${old} can't be removed after its captures moved into the backlog: ${/** @type {any} */ (e)?.message}`);
  }
  return null;
}

/**
 * Add a rough item at the bottom of the backlog (D-11). The payload's `name` is required; `epic` defaults to none and `done_when` to no lines.
 * @param {string} agile @param {unknown} input
 */
export function addBacklogItem(agile, input) {
  const bad = inputProblem(input, ['name', 'epic', 'done_when'], ['name']);
  if (bad) return no(bad);
  const given = /** @type {AgileRecord} */ (input);
  const fields = { name: given.name, epic: 'epic' in given ? given.epic : '', done_when: 'done_when' in given ? given.done_when : [] };
  const wrong = recordProblem({ id: 'BL-1', ...fields, outcome: '', requirements: [], spine_decisions: [] }, ITEM_FIELDS);
  if (wrong) return no(`the item ${wrong}`);
  return underAgileLock(agile, () => {
    const gone = epicRefusal(agile, fields.epic);
    if (gone) return gone;
    const migrated = moveOldCaptures(agile);
    if (migrated) return migrated;
    const file = backlogFile(agile);
    const had = readBacklogOrSeed(agile);
    if (had.ok === false) return had;
    const made = addItem(had.backlog, fields);
    if ('reason' in made) return made;
    const { backlog, item } = made;
    writeBacklog(file, backlog);
    const now = readBacklog(file);
    return now.ok === false ? now : { ok: /** @type {const} */ (true), record: item };
  });
}

/**
 * Move one listed entry: to the top, to a 1-based position, or before or after another entry. The answer's record is the new order.
 * @param {string} agile @param {string} entry @param {import('./agile-backlog.mjs').Placement} where
 */
export function moveBacklogEntry(agile, entry, where) {
  if (!validItemId(entry) && !validStoryId(entry)) return no(`${JSON.stringify(entry)} is not an item ID like BL-1 or a story ID like ST-1`, 'bad-id');
  return underAgileLock(agile, () => {
    const migrated = moveOldCaptures(agile);
    if (migrated) return migrated;
    const file = backlogFile(agile);
    const had = readBacklogOrSeed(agile);
    if (had.ok === false) return had;
    const moved = moveEntry(had.backlog, entry, where);
    if (moved.ok === false) return moved;
    if (moved.backlog.order.every((entry, i) => entry === had.backlog.order[i])) {
      return { ok: /** @type {const} */ (true), changed: false, record: had.backlog.order };
    }
    writeBacklog(file, moved.backlog);
    const now = readBacklog(file);
    return now.ok === false ? now : { ok: /** @type {const} */ (true), changed: true, record: now.backlog.order };
  });
}

/**
 * Drop one listed item from the backlog's order. Its record stays in `items`, as a cut item's does, so its ID is never handed out again.
 * A story isn't dropped here: it has a record of its own and may be in a sprint.
 * @param {string} agile @param {string} id
 */
export function dropBacklogItem(agile, id) {
  if (validStoryId(id)) return no(`${id} is a story, and only a backlog item is dropped`, 'bad-id');
  if (!validItemId(id)) return no(`${JSON.stringify(id)} is not an item ID like BL-1`, 'bad-id');
  return underAgileLock(agile, () => {
    const migrated = moveOldCaptures(agile);
    if (migrated) return migrated;
    const file = backlogFile(agile);
    const had = readBacklogOrSeed(agile);
    if (had.ok === false) return had;
    if (!had.backlog.order.includes(id)) return no(`${id} is not in the backlog's order, so it is already cut, dropped or unknown`, 'not-listed');
    writeBacklog(file, removeEntries(had.backlog, [id]));
    const now = readBacklog(file);
    return now.ok === false ? now : { ok: /** @type {const} */ (true), record: now.backlog.order };
  });
}

/**
 * Rewrite one item's done-when lines (BL-46), listed or cut, and the copy of them in every open sprint file that holds one, as one journaled write. A sprint copied them at
 * its planning, so without this the item and its sprint would judge different lines. A closed sprint keeps its copy as it was judged. Lines emptied take the sprint's copy
 * out, as planning makes none for an item with none.
 * @param {string} agile @param {string} id @param {unknown} input {done_when: [...]}
 */
export function editBacklogItem(agile, id, input) {
  if (validStoryId(id)) return no(`${id} is a story, and only a backlog item has done-when lines`, 'bad-id');
  if (!validItemId(id)) return no(`${JSON.stringify(id)} is not an item ID like BL-1`, 'bad-id');
  const bad = inputProblem(input, ['done_when'], ['done_when']);
  if (bad) return no(bad);
  const lines = /** @type {AgileRecord} */ (input).done_when;
  return underAgileLock(agile, () => {
    const migrated = moveOldCaptures(agile);
    if (migrated) return migrated;
    const had = readBacklogOrSeed(agile);
    if (had.ok === false) return had;
    const old = had.backlog.items.find((it) => it.id === id);
    if (!old) return no(`${id} is not an item the backlog holds`, 'not-listed');
    const item = { ...old, done_when: lines };
    const wrong = recordProblem(item, ITEM_FIELDS);
    if (wrong) return no(`the item ${wrong}`);
    /** @type {{path: string, text: string}[]} */
    const writes = [];
    /** @type {number[]} */
    const sprints = [];
    for (const n of sprintNumbers(agile)) {
      const got = readSprint(agile, n);
      if (got.ok === false) return got;
      const copies = /** @type {{item: string, lines: string[]}[]} */ (got.record.done_when);
      // a closed sprint was judged against the lines it holds, so they stay
      if (got.record.status === 'closed') continue;
      const existing = copies.find((e) => e.item === id);
      if (!existing && lines.length) {
        let included = false;
        for (const story of got.record.stories) {
          const read = readStory(agile, story);
          if (read.ok === false) return read;
          if (read.record.item === id) { included = true; break; }
        }
        if (!included) continue;
      }
      if (JSON.stringify(existing?.lines ?? []) === JSON.stringify(lines)) continue;
      const copy = { item: id, lines: [...lines] };
      const done_when = !lines.length ? copies.filter((e) => e.item !== id)
        : existing ? copies.map((e) => e.item === id ? copy : e) : [...copies, copy];
      writes.push({ path: sprintFile(agile, n), text: recordText({ ...got.record, done_when }) });
      sprints.push(n);
    }
    if (JSON.stringify(old.done_when) !== JSON.stringify(lines)) {
      writes.push({ path: backlogFile(agile), text: recordText({ ...had.backlog, items: had.backlog.items.map((it) => (it.id === id ? item : it)) }) });
    }
    if (!writes.length) return { ok: /** @type {const} */ (true), changed: false, record: item, sprints };
    const wrote = writeTogether(agile, writes);
    if (wrote.ok === false) return wrote;
    return { ok: /** @type {const} */ (true), changed: true, record: item, sprints };
  });
}

/**
 * What is wrong with a cut payload's stories, or null; checked before the lock since none of it reads the project. A builds-on entry is
 * a story ID, or a whole number naming an earlier place in the list. `extra` names the other fields the payload must carry (a split's `rev`).
 * @param {unknown} input @param {string[]} [extra] @returns {string | null}
 */
function cutProblem(input, extra = []) {
  const bad = inputProblem(input, ['stories', ...extra, ...(extra.includes('rev') ? ['repoint'] : [])], ['stories', ...extra]);
  if (bad) return bad;
  const { stories } = /** @type {AgileRecord} */ (input);
  if (!Array.isArray(stories) || stories.length === 0) return 'the payload lists no story';
  for (const [i, entry] of stories.entries()) {
    const place = i + 1;
    const wrong = inputProblem(entry, STORY_CONTENT, ['delivers', 'acceptance', 'files', 'builds_on']);
    if (wrong) return `story ${place}: ${wrong}`;
    const given = /** @type {AgileRecord} */ (entry);
    if (!Array.isArray(given.builds_on)) return `story ${place}: field builds_on must be a list of story IDs like ST-1 or earlier places`;
    for (const b of given.builds_on) {
      if (typeof b === 'number' && !(Number.isInteger(b) && b >= 1 && b < place)) return `story ${place}: builds_on names place ${b}, which is not an earlier place in the list`;
    }
    // a place number stands in as a valid ID, so the same content rules that story add applies read the rest
    const shaped = { size: '', plan: '', result: '', requirements: [], ...given, builds_on: given.builds_on.map((/** @type {unknown} */ b) => (typeof b === 'number' ? 'ST-1' : b)) };
    const invalid = recordProblem({ id: 'ST-1', status: 'backlog', epic: '', item: '', ...freshBuild(), ...shaped }, STORY_FIELDS);
    if (invalid) return `story ${place}: the story ${invalid}`;
  }
  return null;
}

/**
 * Cut one backlog item into stories in its place (D-11, D-12). Every check runs before the first write: the item is listed, its epic reads
 * valid, the stories' content and links are valid. The new stories and the backlog then go down as one journaled write, the backlog last,
 * so an interrupted cut is finished by the next locked call and a retry finds the item already cut. The item's own record is not written.
 * @param {string} agile @param {string} id @param {unknown} input {stories: [...]}, each entry story add's content fields but epic
 */
export function cutBacklogItem(agile, id, input) {
  if (validStoryId(id)) return no(`${id} is a story, and only a backlog item is cut`, 'bad-id');
  if (!validItemId(id)) return no(`${JSON.stringify(id)} is not an item ID like BL-1`, 'bad-id');
  const bad = cutProblem(input);
  if (bad) return no(bad);
  const entries = /** @type {AgileRecord[]} */ (/** @type {AgileRecord} */ (input).stories);
  const unplaced = plannedEntryRefusal(entries);
  if (unplaced) return unplaced;
  return underAgileLock(agile, () => {
    const migrated = moveOldCaptures(agile);
    if (migrated) return migrated;
    const file = backlogFile(agile);
    const had = readBacklogOrSeed(agile);
    if (had.ok === false) return had;
    const item = had.backlog.items.find((it) => it.id === id);
    if (!item || !had.backlog.order.includes(id)) return no(`${id} is not in the backlog's order, so it is already cut or unknown`, 'not-listed');
    const gone = epicRefusal(agile, item.epic);
    if (gone) return gone;
    const existing = entries.flatMap((e) => e.builds_on.filter((/** @type {unknown} */ b) => typeof b === 'string'));
    const unbuilt = buildsOnRefusal(agile, null, existing);
    if (unbuilt) return unbuilt;
    const first = storyIdNumber(nextStoryId(agile)) ?? 1;
    const ids = entries.map((_, i) => storyId(first + i));
    const records = entries.map((e, i) => ({ id: ids[i], delivers: e.delivers, acceptance: e.acceptance, files: e.files,
      builds_on: e.builds_on.map((/** @type {unknown} */ b) => (typeof b === 'number' ? ids[b - 1] : b)),
      epic: item.epic, size: e.size ?? '', item: id, plan: e.plan ?? '', result: e.result ?? '', status: 'backlog', ...freshBuild(),
      requirements: e.requirements ?? (entries.length === 1 ? item.requirements : []) }));
    const cut = cutEntry(had.backlog, id, ids);
    if (cut.ok === false) return cut;
    const wrote = writeTogether(agile, [...records.map((r) => ({ path: storyRecord(agile, r.id), text: recordText(r) })), { path: file, text: recordText(cut.backlog) }]);
    if (wrote.ok === false) return wrote;
    const out = [];
    for (const r of records) {
      const now = readStory(agile, r.id);
      if (now.ok === false) return now;
      out.push(now.record);
    }
    return { ok: /** @type {const} */ (true), record: out };
  });
}

/**
 * What a revision covers besides a story's own file: which stories build on each story. Read once under the lock, so every story handed a
 * rev in one call gets it from the same view. The backlog's order stays out, or a run's own cut would turn its later splits stale.
 * @param {string} agile
 * @returns {{builtOnBy: Map<string, string[]>}}
 */
function revContext(agile) {
  /** @type {Map<string, string[]>} */
  const builtOnBy = new Map();
  for (const r of allStories(agile).records.values()) {
    for (const b of r.builds_on) builtOnBy.set(b, [...(builtOnBy.get(b) ?? []), r.id]);
  }
  for (const ids of builtOnBy.values()) ids.sort((a, b) => (storyIdNumber(a) ?? 0) - (storyIdNumber(b) ?? 0));
  return { builtOnBy };
}

/**
 * A story's revision: the first 16 hex characters of the sha256 of its file's bytes and the sorted IDs of the stories that build on it. A
 * split always rewrites the file, and a link another story adds changes the list, so either turns an old rev stale. Every rev comes from here, under the lock.
 * @param {string} agile @param {string} id @param {{builtOnBy: Map<string, string[]>}} ctx
 */
function revOf(agile, id, ctx) {
  return createHash('sha256').update(readFileSync(storyRecord(agile, id))).update('\0')
    .update(JSON.stringify(ctx.builtOnBy.get(id) ?? [])).digest('hex').slice(0, 16);
}

/** A refusal that carries its own hint, for agile.mjs to print in place of the generic one. @param {string} detail @param {string} reason @param {string} hint @returns {Refused} */
const noHint = (detail, reason, hint) => ({ ...no(detail, reason), hint });

/** S-07's one rule for a plan: it is saved only for a story in an open sprint. @param {string} detail */
const planNeedsSprint = (detail) => noHint(detail, 'no-sprint', 'put the story in a sprint first, then send its plan; nothing was written');

/** A cut or split writes stories that are in no sprint, so the first of them sent with a plan is refused. @param {AgileRecord[]} entries @returns {Refused | null} */
function plannedEntryRefusal(entries) {
  const at = entries.findIndex((e) => typeof e.plan === 'string' && e.plan !== '');
  return at < 0 ? null : planNeedsSprint(`story ${at + 1}: a plan is saved only for a story in an open sprint, and the stories written here are in none`);
}

/**
 * Split one backlog story in place (BACKLOG-05, D-25). The first entry of the payload's `stories` rewrites the story's content fields, so its ID,
 * item and epic stay. A dependent keeps that ID unless repoint names the parts it needs instead.
 * Every check runs before the first write. The parts and dependencies go down as one journaled write, the backlog last. `rev` is the story's
 * revision as a show gave it: a story that changed since, or one already split from that read, is refused as stale. A first part that leaves
 * the story's file as it is would only add stories, and a replay could add them twice, so it's refused. No size is checked here.
 * @param {string} agile @param {string} id @param {unknown} input {rev, stories, repoint?: [{story, parts}]}, with part numbers starting at 1
 */
export function splitBacklogStory(agile, id, input) {
  if (validItemId(id)) return noHint(`${id} is a backlog item, and only a story is split`, 'bad-id', 'cut an item with backlog cut, then re-run; nothing was written');
  if (!validStoryId(id)) return no(`${JSON.stringify(id)} is not a story ID like ST-1`, 'bad-id');
  const bad = cutProblem(input, ['rev']);
  if (bad) return no(bad);
  const { rev, stories, repoint = [] } = /** @type {AgileRecord} */ (input);
  if (!Array.isArray(repoint)) return no('field repoint must be a list of stories and their parts');
  if (typeof rev !== 'string') return no('field rev must be text, the revision a show gave');
  if (stories.length < 2) return noHint(`the payload lists ${stories.length} story, and a split makes at least two`, 'one-story', 'change a story that only changes with story edit, then re-run; nothing was written');
  const entries = /** @type {AgileRecord[]} */ (stories);
  const unplaced = plannedEntryRefusal(entries);
  if (unplaced) return unplaced;
  return underAgileLock(agile, () => {
    const migrated = moveOldCaptures(agile);
    if (migrated) return migrated;
    const had = readStory(agile, id);
    if (had.ok === false) return had;
    const story = had.record;
    // D-12: a held ready story that went back is split too, once no open sprint lists it; every part is written in backlog status with an empty held mark
    const held = story.status === 'ready' && story.held !== '';
    if (story.status !== 'backlog' && !held) return no(`${id} is ${story.status}, and only a story in backlog, or a held ready one, is split`, 'not-backlog');
    if (held) {
      for (const n of sprintNumbers(agile)) {
        const got = readSprint(agile, n);
        if (got.ok === false) return got;
        if (got.record.status !== 'closed' && got.record.stories.includes(id)) {
          return noHint(`${id} is held, and sprint ${n}, which isn't closed, still lists it`, 'sprint-holds', `close sprint ${n} with its retrospective, then re-run; nothing was written`);
        }
      }
    }
    const listed = readBacklogOrSeed(agile);
    if (listed.ok === false) return listed;
    if (!listed.backlog.order.includes(id)) return no(`${id} is not in the backlog's order`, 'not-listed');
    if (rev !== revOf(agile, id, revContext(agile))) {
      return noHint(`${id} changed since it was shown, so the rev ${rev} is no longer its revision`, 'stale', 'show the story again, propose the split again, then re-run; nothing was written');
    }
    const named = (/** @type {AgileRecord} */ e) => e.builds_on.filter((/** @type {unknown} */ b) => typeof b === 'string');
    const unbuilt = buildsOnRefusal(agile, null, entries.flatMap(named));
    if (unbuilt) return unbuilt;
    const first = storyIdNumber(nextStoryId(agile)) ?? 1;
    const ids = [id, ...entries.slice(1).map((_, i) => storyId(first + i))];
    const records = entries.map((e, i) => ({ id: ids[i], delivers: e.delivers, acceptance: e.acceptance, files: e.files,
      builds_on: e.builds_on.map((/** @type {unknown} */ b) => (typeof b === 'number' ? ids[b - 1] : b)),
      epic: story.epic, size: e.size ?? '', item: story.item, plan: e.plan ?? '', result: e.result ?? '', status: 'backlog',
      // the story being split keeps what it holds, and a part that is new starts with none
      ...(i === 0 ? { ...freshBuild(), range: story.range, no_commit: story.no_commit } : freshBuild()), requirements: e.requirements ?? story.requirements }));
    // the story as the read took it, in whatever field order the file holds: an older file lacks fields the fill supplies, so its bytes can't be compared
    if (isDeepStrictEqual(records[0], story)) {
      return noHint(`the first part leaves ${id} as it is, so the split would only add stories`, 'no-change', "make the first part the story's own smaller share, then re-run; nothing was written");
    }
    const existing = allStories(agile).records;
    const changed = new Map();
    for (const point of repoint) {
      if (!plain(point) || !onlyKeys(point, ['story', 'parts']) || !validStoryId(point.story) || changed.has(point.story)
        || !Array.isArray(point.parts) || !point.parts.every((i) => Number.isInteger(i) && i >= 1 && i <= ids.length)) {
        return no('each repoint entry needs a distinct story and a parts list of positions starting at 1');
      }
      const dependent = existing.get(point.story);
      if (!dependent?.builds_on.includes(id)) return no(`${point.story} does not build on ${id}`, 'bad-link');
      const parts = point.parts.map((i) => ids[i - 1]);
      const builds_on = [...new Set(dependent.builds_on.flatMap((b) => b === id ? parts : [b]))];
      changed.set(point.story, { ...dependent, builds_on });
    }
    const updates = [...records, ...changed.values()];
    const links = new Map([...existing].map(([key, r]) => [key, r.builds_on]));
    for (const r of updates) links.set(r.id, r.builds_on);
    const cycle = buildsOnCycle(links);
    if (cycle) return no(`builds_on would close a cycle: ${cycle.join(' -> ')}`, 'builds-cycle');
    const cut = cutEntry(listed.backlog, id, ids);
    if (cut.ok === false) return cut;
    const wrote = writeTogether(agile, [...updates.map((r) => ({ path: storyRecord(agile, r.id), text: recordText(r) })), { path: backlogFile(agile), text: recordText(cut.backlog) }]);
    if (wrote.ok === false) return wrote;
    const out = [];
    for (const r of records) {
      const now = readStory(agile, r.id);
      if (now.ok === false) return now;
      out.push(now.record);
    }
    return { ok: /** @type {const} */ (true), record: out, repointed: [...changed.keys()] };
  });
}

/**
 * One story with its revision and the stories that build on it, so a split shows what it may cut off (plan review finding 2).
 * @param {string} agile @param {string} id
 */
export function showStory(agile, id) {
  return underAgileLock(agile, () => {
    const got = readStory(agile, id);
    if (got.ok === false) return got;
    let item = null;
    if (got.record.item) {
      const listed = readBacklogOrSeed(agile);
      if (listed.ok === false) return listed;
      item = listed.backlog.items.find((it) => it.id === got.record.item) ?? null;
    }
    const ctx = revContext(agile);
    return { ok: /** @type {const} */ (true), record: got.record, item, rev: revOf(agile, id, ctx), built_on_by: ctx.builtOnBy.get(id) ?? [] };
  });
}

/**
 * The backlog in order, each entry with its record: an item's own, and a story's read through readStory. A story whose record
 * doesn't read valid refuses the show, since every read validates. The first show moves the old capture file's captures in, under the
 * lock, so refinement sees them; a refusal from that refuses the show and writes nothing.
 * @param {string} agile
 */
export function showBacklog(agile) {
  return underAgileLock(agile, () => {
    const migrated = moveOldCaptures(agile);
    if (migrated) return migrated;
    return listBacklog(agile);
  });
}

/** @param {string} agile */
function listBacklog(agile) {
  const had = readBacklogOrSeed(agile);
  if (had.ok === false) return had;
  const items = new Map(had.backlog.items.map((it) => [it.id, it]));
  const ctx = revContext(agile);
  const entries = [];
  for (const id of had.backlog.order) {
    if (validItemId(id)) { entries.push({ id, kind: 'item', record: items.get(id) }); continue; }
    const got = readStory(agile, id);
    if (got.ok === false) return no(`${id} is in the backlog but doesn't read valid: ${got.detail}`, got.reason);
    entries.push({ id, kind: 'story', record: got.record, rev: revOf(agile, id, ctx) });
  }
  return { ok: /** @type {const} */ (true), record: entries };
}
