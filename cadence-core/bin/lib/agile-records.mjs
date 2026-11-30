// @ts-check
// agile-records.mjs - reads, validates and writes the agile path's epic and story records (D-13), and nothing else does
// every read validates, since no hook stops a hand edit; a refusal is a value naming the file and the problem, never a throw
// every write takes the agile folder's one lock, reads what it depends on inside it, and goes through the planning store
'use strict';

import { lstatSync, readFileSync, readdirSync } from 'node:fs';
import { dirname } from 'node:path';
import {
  agileLockFile, epicFile, storiesDir, storyId, storyIdNumber, storyIdOfFile, storyRecord, validEpicId, validStoryId,
} from './agile-paths.mjs';
import { atomicWrite, makeDir, withPlanningFileLock } from './planning-store.mjs';

/** @typedef {Record<string, any>} AgileRecord */
/** @typedef {{ok: false, reason: string, detail: string}} Refused */

export const STORY_STATUSES = Object.freeze(['backlog', 'ready', 'in-progress', 'review', 'done']);
export const EPIC_STATUSES = Object.freeze(['open', 'done']);

/** A field's kind is a name below, or the list of values it may hold. @typedef {string | readonly string[]} Kind */

/** @type {Record<string, Kind>} */
const STORY_FIELDS = {
  id: 'story-id', delivers: 'text', acceptance: 'texts', files: 'paths', builds_on: 'story-ids', epic: 'epic-or-empty',
  plan: 'text', result: 'text', status: STORY_STATUSES,
};

/** @type {Record<string, Kind>} */
const EPIC_FIELDS = { id: 'epic-id', name: 'text', outcome: 'text', status: EPIC_STATUSES };

/** What a story's content is: the fields a make gives and an edit replaces. The rest are the script's. */
const STORY_CONTENT = ['delivers', 'acceptance', 'files', 'builds_on', 'plan', 'result'];

/** @param {unknown} v */
const plain = (v) => typeof v === 'object' && v !== null && !Array.isArray(v);

/** A path a record names is inside the repository: not rooted, no `..` step, no control character. @param {unknown} p */
function repoRelative(p) {
  return typeof p === 'string' && p !== '' && !/^([/\\]|[A-Za-z]:)/.test(p) && !/[\u0000-\u001f]/.test(p) && !p.split(/[/\\]/).includes('..');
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
    case 'story-id': return validStoryId(v) ? null : 'must be a story ID like ST-1';
    case 'epic-id': return validEpicId(v) ? null : 'must be an epic ID like E-02';
    case 'epic-or-empty': return v === '' || validEpicId(v) ? null : 'must be an epic ID like E-02, or empty';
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
 * @param {string} file @param {Record<string, Kind>} fields @param {string} idKey @param {string | number} id
 * @returns {{ok: true, record: AgileRecord} | Refused}
 */
export function readRecord(file, fields, idKey, id) {
  let st;
  try { st = lstatSync(file); } catch (e) {
    return /** @type {any} */ (e)?.code === 'ENOENT' ? no(`${file} is not there`, 'no-record') : no(`${file} can't be read: ${/** @type {any} */ (e)?.message}`, 'invalid-record');
  }
  if (!st.isFile()) return no(`${file} is a link or folder, not a record`, 'invalid-record');
  let rec;
  try { rec = JSON.parse(readFileSync(file, 'utf8')); } catch (e) {
    return no(`${file} isn't JSON: ${/** @type {any} */ (e)?.message}`, 'invalid-record');
  }
  const bad = recordProblem(rec, fields);
  if (bad) return no(`${file} ${bad}`, 'invalid-record');
  if (rec[idKey] !== id) return no(`${file} says its ${idKey} is ${JSON.stringify(rec[idKey])}, not ${id}`, 'invalid-record');
  return { ok: true, record: rec };
}

/** @param {string} agile @param {string} id */
export function readEpic(agile, id) {
  if (!validEpicId(id)) return no(`${JSON.stringify(id)} is not an epic ID like E-02`, 'bad-id');
  return readRecord(epicFile(agile, id), EPIC_FIELDS, 'id', id);
}

/** @param {string} agile @param {string} id */
export function readStory(agile, id) {
  if (!validStoryId(id)) return no(`${JSON.stringify(id)} is not a story ID like ST-1`, 'bad-id');
  return readRecord(storyRecord(agile, id), STORY_FIELDS, 'id', id);
}

/** @param {string} file @param {AgileRecord} rec */
export function writeRecord(file, rec) {
  makeDir(dirname(file));
  atomicWrite(file, `${JSON.stringify(rec, null, 2)}\n`);
}

/**
 * `fn` under the agile folder's one lock, so a read and the write that depends on it are one step.
 * @template T @param {string} agile @param {() => T} fn @returns {T | Refused}
 */
export function underAgileLock(agile, fn) {
  const held = withPlanningFileLock(agileLockFile(agile), fn, 'agile-locked');
  return held.ok === false ? no(held.detail, held.reason) : held.value;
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
  const rec = { id, name, outcome, status: 'open' };
  const wrong = recordProblem(rec, EPIC_FIELDS);
  if (wrong) return no(`the epic ${wrong}`);
  return underAgileLock(agile, () => {
    const file = epicFile(agile, id);
    try { lstatSync(file); return no(`${file} is already there`, 'exists'); } catch { /* nothing by that ID yet */ }
    writeRecord(file, rec);
    return readRecord(file, EPIC_FIELDS, 'id', id);
  });
}

/** The next story ID: one more than the highest record in the stories folder, the project's one counter. @param {string} agile */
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

/**
 * Make a story, backlog, with the next ID. A story that names an epic needs that epic's record to read valid.
 * @param {string} agile @param {unknown} input @returns {{ok: true, record: AgileRecord} | Refused}
 */
export function makeStory(agile, input) {
  const bad = inputProblem(input, [...STORY_CONTENT, 'epic'], ['delivers', 'acceptance', 'files', 'builds_on']);
  if (bad) return no(bad);
  const given = /** @type {AgileRecord} */ (input);
  /** @type {AgileRecord} */
  const content = { epic: '', plan: '', result: '' };
  for (const k of [...STORY_CONTENT, 'epic']) if (k in given) content[k] = given[k];
  const wrong = recordProblem({ id: 'ST-1', status: 'backlog', ...content }, STORY_FIELDS);
  if (wrong) return no(`the story ${wrong}`);
  return underAgileLock(agile, () => {
    const gone = epicRefusal(agile, content.epic);
    if (gone) return gone;
    const id = nextStoryId(agile);
    const rec = { id, delivers: content.delivers, acceptance: content.acceptance, files: content.files, builds_on: content.builds_on,
      epic: content.epic, plan: content.plan, result: content.result, status: 'backlog' };
    writeRecord(storyRecord(agile, id), rec);
    return readRecord(storyRecord(agile, id), STORY_FIELDS, 'id', id);
  });
}

/**
 * Replace the fields of a story's content that the payload carries. Its ID, epic and status are not here: the epic is the
 * link a sprint was checked against, and a status moves only through the transition table.
 * @param {string} agile @param {string} id @param {unknown} input @returns {{ok: true, record: AgileRecord} | Refused}
 */
export function editStory(agile, id, input) {
  if (!validStoryId(id)) return no(`${JSON.stringify(id)} is not a story ID like ST-1`, 'bad-id');
  const bad = inputProblem(input, STORY_CONTENT, []);
  if (bad) return no(bad);
  const given = /** @type {AgileRecord} */ (input);
  if (Object.keys(given).length === 0) return no('the payload carries no field to replace');
  return underAgileLock(agile, () => {
    const had = readStory(agile, id);
    if (!had.ok) return had;
    const rec = { ...had.record, ...given };
    const wrong = recordProblem(rec, STORY_FIELDS);
    if (wrong) return no(`the story ${wrong}`);
    writeRecord(storyRecord(agile, id), rec);
    return readRecord(storyRecord(agile, id), STORY_FIELDS, 'id', id);
  });
}
