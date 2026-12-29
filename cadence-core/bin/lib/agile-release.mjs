// @ts-check
// agile-release.mjs - reads one release's stored record back, for the landing that still names its branch after it
'use strict';

import { lstatSync, readFileSync } from 'node:fs';
import { releaseRecord, validEpicId, validStoryId } from './agile-paths.mjs';
import { isRequirementId } from './planning-files.mjs';
import { isPlainObject } from './text-util.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */

/** @param {string} detail @param {string} [reason] @returns {Refused} */
const no = (detail, reason = 'invalid') => ({ ok: false, reason, detail });

const RELEASE_KEYS = ['version', 'title', 'cut_at', 'epics'];
const EPIC_KEYS = ['id', 'name', 'stories'];
const STORY_KEYS = ['id', 'delivers', 'requirements'];
const COMMIT = /^[0-9a-f]{40,64}$/;

/** @param {unknown} v @param {string[]} keys */
const exactly = (v, keys) => isPlainObject(v) && Object.keys(v).length === keys.length && keys.every((k) => k in v);

/** What a release record holds wrong against the shape D-11 gives it, or null. @param {unknown} rec @param {string} version */
function releaseProblem(rec, version) {
  if (!exactly(rec, RELEASE_KEYS)) return `is not an object of exactly ${RELEASE_KEYS.join(', ')}`;
  const r = /** @type {Record<string, any>} */ (rec);
  if (r.version !== version) return `says its version is ${JSON.stringify(r.version)}, not ${version}`;
  if (typeof r.title !== 'string' || !/^[^\r\n]+$/.test(r.title)) return 'field title must be one line of text';
  if (typeof r.cut_at !== 'string' || !COMMIT.test(r.cut_at)) return 'field cut_at must be a full commit ID';
  if (!Array.isArray(r.epics)) return 'field epics must be a list';
  for (const [i, e] of r.epics.entries()) {
    if (!exactly(e, EPIC_KEYS)) return `epic entry ${i + 1} is not an object of exactly ${EPIC_KEYS.join(', ')}`;
    if (e.id !== '' && !validEpicId(e.id)) return `epic entry ${i + 1} has an id that is neither an epic ID nor empty`;
    if (typeof e.name !== 'string') return `epic entry ${i + 1} has a name that is not text`;
    if (!Array.isArray(e.stories)) return `epic entry ${i + 1} has stories that are not a list`;
    for (const s of e.stories) {
      if (!exactly(s, STORY_KEYS) || !validStoryId(s.id) || typeof s.delivers !== 'string') return `epic entry ${i + 1} holds a story that is not {id, delivers, requirements}`;
      if (!Array.isArray(s.requirements) || !s.requirements.every((/** @type {unknown} */ x) => typeof x === 'string' && isRequirementId(x))) return `story ${s.id} field requirements must be a list of requirement IDs`;
    }
  }
  return null;
}

/**
 * One release's stored record, read back and validated: `no-record` when there is no file, and `invalid-record` naming the file when what is there isn't a record of this version.
 * @param {string} agile @param {string} version a version that passes `tagSafeVersion`
 * @returns {{ok: true, record: Record<string, any>} | Refused}
 */
export function readRelease(agile, version) {
  const file = releaseRecord(agile, version);
  let st;
  try { st = lstatSync(file); } catch (e) {
    return /** @type {any} */ (e)?.code === 'ENOENT' ? no(`${file} is not there`, 'no-record') : no(`${file} can't be read: ${/** @type {any} */ (e)?.message}`, 'invalid-record');
  }
  if (!st.isFile()) return no(`${file} is a link or folder, not a record`, 'invalid-record');
  let text;
  try { text = readFileSync(file, 'utf8'); } catch (e) { return no(`${file} can't be read: ${/** @type {any} */ (e)?.message}`, 'invalid-record'); }
  return parseRelease(text, version, file);
}

/**
 * A release's record from its text. `where` names the text in a refusal.
 * @param {string} text @param {string} version @param {string} where @returns {{ok: true, record: Record<string, any>} | Refused}
 */
function parseRelease(text, version, where) {
  let rec;
  try { rec = JSON.parse(text); } catch (e) { return no(`${where} isn't JSON: ${/** @type {any} */ (e)?.message}`, 'invalid-record'); }
  const bad = releaseProblem(rec, version);
  return bad ? no(`${where} ${bad}`, 'invalid-record') : { ok: /** @type {const} */ (true), record: rec };
}
