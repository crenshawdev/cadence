// @ts-check
// agile-release.mjs - what a release would ship, read-only (D-19): the done stories of every sprint whose review has finished and that no earlier release shipped, grouped by epic
// no git child here: agile.mjs hands the git reads over, as it does for `reviewStanding`
'use strict';

import { lstatSync, readFileSync, readdirSync } from 'node:fs';
import { releaseRecord, releasesDir, tagSafeVersion, validEpicId, validStoryId } from './agile-paths.mjs';
import { readEpic, readSprint, readStory, sprintNumbers, underAgileLock } from './agile-records.mjs';
import { reviewStanding } from './agile-step.mjs';
import { isRequirementId } from './planning-files.mjs';
import { isPlainObject } from './text-util.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */
/** @typedef {{id: string, delivers: string, requirements: string[]}} ReleaseStory */
/** @typedef {{id: string, name: string, stories: ReleaseStory[]}} ReleaseEpic */

/** @param {string} detail @param {string} [reason] @returns {Refused} */
const no = (detail, reason = 'invalid') => ({ ok: false, reason, detail });

/** @param {string} a @param {string} b */
const byCodeUnit = (a, b) => (a < b ? -1 : a > b ? 1 : 0);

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
  let rec;
  try { rec = JSON.parse(readFileSync(file, 'utf8')); } catch (e) { return no(`${file} isn't JSON: ${/** @type {any} */ (e)?.message}`, 'invalid-record'); }
  const bad = releaseProblem(rec, version);
  return bad ? no(`${file} ${bad}`, 'invalid-record') : { ok: true, record: rec };
}

/**
 * Every earlier release's record. A folder whose name isn't a version git takes as a tag, or that holds no `release.json`, is named in `skipped` and read as no release; a tag-safe folder whose
 * `release.json` doesn't read valid refuses, since passing it over would put its stories into the next release (D-08).
 * @param {string} agile @returns {{ok: true, records: Record<string, any>[], skipped: {name: string, why: string}[]} | Refused}
 */
function earlierReleases(agile) {
  /** @type {string[]} */
  let names = [];
  try { names = readdirSync(releasesDir(agile)); } catch (e) {
    if (/** @type {any} */ (e)?.code !== 'ENOENT') return no(`${releasesDir(agile)} can't be read: ${/** @type {any} */ (e)?.message}`, 'invalid-record');
  }
  /** @type {Record<string, any>[]} */
  const records = [];
  /** @type {{name: string, why: string}[]} */
  const skipped = [];
  for (const name of names.sort(byCodeUnit)) {
    if (!tagSafeVersion(name)) { skipped.push({ name, why: "not a version git takes as a tag, so it is read as no release" }); continue; }
    const got = readRelease(agile, name);
    if (got.ok === false) {
      if (got.reason !== 'no-record') return got;
      skipped.push({ name, why: 'holds no release.json, so it is read as no release' });
      continue;
    }
    records.push(got.record);
  }
  return { ok: true, records, skipped };
}

/**
 * What a release cut now would ship (D-13, D-08), for a caller that holds the agile lock: a story ships when it is done and the last sprint that lists it has finished its review, as
 * `reviewStanding` answers, and no earlier release record lists it. Grouped by epic in the order each epic's first story comes, standalone stories last under an empty ID.
 * @param {string} agile @param {() => any} gitFor the git reads `reviewStanding` makes
 */
export function gatherLocked(agile, gitFor) {
  const earlier = earlierReleases(agile);
  if (earlier.ok === false) return earlier;
  const shipped = new Set(earlier.records.flatMap((r) => r.epics.flatMap((/** @type {ReleaseEpic} */ e) => e.stories.map((s) => s.id))));

  /** @type {Record<string, any>[]} */
  const sprints = [];
  /** @type {Map<string, number>} the last sprint, by number, that lists each story */
  const last = new Map();
  for (const n of sprintNumbers(agile)) {
    const got = readSprint(agile, n);
    if (got.ok === false) return got;
    sprints.push(got.record);
    for (const id of got.record.stories) last.set(id, n);
  }

  /** @type {Map<string, ReleaseEpic>} */
  const groups = new Map();
  for (const rec of sprints) {
    const mine = rec.stories.filter((/** @type {string} */ id) => last.get(id) === rec.number && !shipped.has(id));
    if (mine.length === 0) continue;
    const held = reviewStanding(rec.number, rec, gitFor);
    if (held.ok === false) return held;
    if (held.standing !== 'finished') continue;
    for (const id of mine) {
      const story = readStory(agile, id);
      if (story.ok === false) return story;
      if (story.record.status !== 'done') continue;
      const epic = story.record.epic;
      let group = groups.get(epic);
      if (group === undefined) {
        let name = '';
        if (epic !== '') {
          const named = readEpic(agile, epic);
          if (named.ok === false) return named;
          name = named.record.name;
        }
        group = { id: epic, name, stories: [] };
        groups.set(epic, group);
      }
      group.stories.push({ id, delivers: story.record.delivers, requirements: story.record.requirements });
    }
  }
  const epics = [...groups.values()].sort((a, b) => Number(a.id === '') - Number(b.id === ''));
  return { ok: /** @type {const} */ (true), epics, skipped: earlier.skipped };
}

/**
 * `release gather`: what a release cut now would ship, under the agile lock so a half-finished write is finished first. It writes nothing.
 * @param {string} agile @param {() => any} gitFor
 */
export function releaseGather(agile, gitFor) {
  return underAgileLock(agile, () => gatherLocked(agile, gitFor));
}
