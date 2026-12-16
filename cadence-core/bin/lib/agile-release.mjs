// @ts-check
// agile-release.mjs - what a release would ship, read-only (D-19): the done stories of every sprint whose review has finished and that no earlier release shipped, grouped by epic
// no git child here: agile.mjs hands the git reads over, as it does for `reviewStanding`, and the unfinished release is worked out from them and stored nowhere (D-18)
'use strict';

import { lstatSync, readFileSync, readdirSync } from 'node:fs';
import { epicsDir, releaseRecord, releasesDir, requirementsFile, tagSafeVersion, validEpicId, validStoryId } from './agile-paths.mjs';
import { allStories, readBacklogOrSeed, readEpic, readSprint, readStory, sprintNumbers, underAgileLock } from './agile-records.mjs';
import { reviewStanding } from './agile-step.mjs';
import { releaseVersionOf } from './agile-setup.mjs';
import { ACTIVE_BULLET, isRequirementId } from './planning-files.mjs';
import { byCodeUnit, fenceScanner, isPlainObject } from './text-util.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */
/** @typedef {{id: string, delivers: string, requirements: string[]}} ReleaseStory */
/** @typedef {{id: string, name: string, stories: ReleaseStory[]}} ReleaseEpic */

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
 * A release's record from its text, wherever the text came from: the working file, or the copy a commit holds. `where` names the text in a refusal.
 * @param {string} text @param {string} version @param {string} where @returns {{ok: true, record: Record<string, any>} | Refused}
 */
export function parseRelease(text, version, where) {
  let rec;
  try { rec = JSON.parse(text); } catch (e) { return no(`${where} isn't JSON: ${/** @type {any} */ (e)?.message}`, 'invalid-record'); }
  const bad = releaseProblem(rec, version);
  return bad ? no(`${where} ${bad}`, 'invalid-record') : { ok: /** @type {const} */ (true), record: rec };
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
 * The IDs `.planning/agile/REQUIREMENTS.md` declares: the bold span of a bullet in the grammar a requirements file has, admitted by `isRequirementId`, on any line outside a code fence and in
 * any section. A file that isn't there declares none; one that is there and can't be read refuses.
 * @param {string} agile @returns {{ok: true, ids: string[]} | Refused}
 */
function declaredIds(agile) {
  const file = requirementsFile(agile);
  let text;
  try { text = readFileSync(file, 'utf8'); } catch (e) {
    return /** @type {any} */ (e)?.code === 'ENOENT' ? { ok: true, ids: [] } : no(`${file} can't be read: ${/** @type {any} */ (e)?.message}`, 'invalid-record');
  }
  const fenced = fenceScanner();
  /** @type {string[]} */
  const ids = [];
  for (const line of text.split('\n')) {
    if (fenced(line)) continue;
    const id = ACTIVE_BULLET.exec(line)?.[1].trim();
    if (id !== undefined && isRequirementId(id)) ids.push(id);
  }
  return { ok: true, ids };
}

/**
 * A requirement ships once all its stories have landed across current and earlier releases. Every other declared ID stays open, listed once in code-unit order.
 * @param {string} agile @param {ReleaseEpic[]} epics what this gather ships @param {Record<string, any>[]} earlier
 * @returns {{ok: true, shipped: string[], open: string[]} | Refused}
 */
function requirementsReport(agile, epics, earlier) {
  /** @type {Set<string>} */
  const shipped = new Set();
  const landed = new Set();
  for (const e of [...epics, ...earlier.flatMap((r) => r.epics)]) for (const s of e.stories) {
    landed.add(s.id);
    for (const id of s.requirements) shipped.add(id);
  }

  /** @type {Set<string>} */
  const named = new Set();
  /** @type {string[]} */
  let epicIds = [];
  try { epicIds = readdirSync(epicsDir(agile)).filter(validEpicId); } catch (e) {
    if (/** @type {any} */ (e)?.code !== 'ENOENT') return no(`${epicsDir(agile)} can't be read: ${/** @type {any} */ (e)?.message}`, 'invalid-record');
  }
  for (const id of epicIds) {
    const got = readEpic(agile, id);
    if (got.ok === false) return got;
    for (const r of got.record.requirements) named.add(r);
  }
  const backlog = readBacklogOrSeed(agile);
  if (backlog.ok === false) return backlog;
  for (const item of backlog.backlog.items) for (const r of item.requirements) named.add(r);
  const stories = allStories(agile);
  if (stories.bad.length) return no(`story ${stories.bad[0].id} doesn't read valid: ${stories.bad[0].detail}`, 'invalid-record');
  for (const rec of stories.records.values()) for (const r of rec.requirements) {
    named.add(r);
    if (!landed.has(rec.id)) shipped.delete(r);
  }
  const declared = declaredIds(agile);
  if (declared.ok === false) return declared;
  for (const r of declared.ids) named.add(r);

  return { ok: true, shipped: [...shipped].sort(byCodeUnit), open: [...named].filter((r) => !shipped.has(r)).sort(byCodeUnit) };
}

/**
 * What a release cut now would ship (D-13, D-08), for a caller that holds the agile lock: a story ships when it is done and the last sprint that lists it has finished its review, as
 * `reviewStanding` answers, and no earlier release record lists it. Grouped by epic in the order each epic's first story comes, standalone stories last under an empty ID.
 * `omit` is the version of a record a re-cut replaces: its stories count as shipped by no release.
 * @param {string} agile @param {() => any} gitFor the git reads `reviewStanding` makes @param {string} [omit]
 */
export function gatherLocked(agile, gitFor, omit, nested = undefined) {
  const found = earlierReleases(agile);
  if (found.ok === false) return found;
  const earlier = omit === undefined ? found : { ...found, records: found.records.filter((r) => r.version !== omit) };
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
  const shipping = [];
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
      shipping.push(story.record);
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
  const requirements = requirementsReport(agile, epics, earlier.records);
  if (requirements.ok === false) return requirements;
  const unfinished = findUnfinished(found.records, gitFor);
  if (unfinished.ok === false) return unfinished;
  const clones = nested ? nested(shipping) : { ok: true, not_moved: [] };
  if (!clones.ok) return clones;
  return { ok: /** @type {const} */ (true), epics, not_moved: clones.not_moved, requirements: { shipped: requirements.shipped, open: requirements.open }, skipped: earlier.skipped, unfinished: unfinished.value };
}

/**
 * The release written and not finished, read from git and stored nowhere (D-18): the first record, by version, that is not finished. A version whose annotated tag is not on the release's commit on main (the tag's
 * own commit when main holds it and it holds the release's commit, else Cadence's merge commit) is `merge` while main doesn't hold the release's commit and `tag` once it does, whatever the release branch gained since; one tagged while its own release branch is still there is `close`. `next` names a call and
 * makes none. A project with no repository, no main or no git reads handed over has nothing to find: null.
 * @param {Record<string, any>[]} records @param {() => any} gitFor
 * @returns {{ok: true, value: Record<string, any> | null} | Refused}
 */
function findUnfinished(records, gitFor) {
  const none = { ok: /** @type {const} */ (true), value: null };
  if (records.length === 0) return none;
  const g = gitFor();
  if (g?.ok === false) return g;
  if (typeof g?.standing !== 'function') return none;
  for (const rec of records) {
    const pin = g.pin(rec.version, rec.cut_at);
    if (pin.ok === false) return pin;
    const at = g.standing(rec.version, pin.sha);
    if (at.ok === false) return at.reason === 'no-main' ? none : at;
    let next = null;
    if (!at.own) next = at.merged ? 'tag' : 'merge';
    // tagged while its own branch is still open: the close is all that's left
    else if (g.releaseTip !== null && releaseVersionOf(g.release) === rec.version) next = 'close';
    if (next === null) continue;
    const stories = rec.epics.reduce((/** @type {number} */ n, /** @type {ReleaseEpic} */ e) => n + e.stories.length, 0);
    const stray = at.own || at.tag.kind === 'none' ? {} : { stray: { kind: at.tag.kind, commit: at.tag.commit } };
    return { ok: true, value: { version: rec.version, next, main: g.main, stories, ...stray } };
  }
  return none;
}

/**
 * `release gather`: what a release cut now would ship, under the agile lock so a half-finished write is finished first. It writes nothing.
 * @param {string} agile @param {() => any} gitFor
 */
export function releaseGather(agile, gitFor, nested = undefined) {
  return underAgileLock(agile, () => gatherLocked(agile, gitFor, undefined, nested));
}

/** One story's line: its ID, what it delivers and the requirement IDs it covers. @param {ReleaseStory} s */
const storyLine = (s) => `- ${s.id}: ${s.delivers.replace(/\n/g, '\n  ')}${s.requirements.length ? ` (${s.requirements.join(', ')})` : ''}`;

/**
 * The notes as text, from the record alone (D-11, D-15): the title on a line of its own and a blank line, so git reads it as a tag message's subject, then each epic by ID and name with its
 * stories, and the standalone ones last under a heading of their own. No requirement that is only open appears, and nothing is read but the record.
 * @param {Record<string, any>} rec
 */
export function renderNotes(rec) {
  /** @type {string[]} */
  const blocks = [];
  for (const e of /** @type {ReleaseEpic[]} */ (rec.epics)) blocks.push([e.id === '' ? 'Stories on their own' : `${e.id}: ${e.name}`, ...e.stories.map(storyLine)].join('\n'));
  return `${[rec.title, ...blocks].join('\n\n')}\n`;
}

/**
 * `release notes`: the stored record of `version` and its notes rendered, read-only. A version that isn't one git takes as a tag, and one with no record, are refused naming it.
 * @param {string} agile @param {string} version
 */
export function releaseNotes(agile, version) {
  if (!tagSafeVersion(version)) {
    return { ...no(`${JSON.stringify(version)} is not a version git takes as a tag, so no release has it`, 'bad-version'), hint: 'give --version a version like 1.0.0, then re-run; nothing was written' };
  }
  return underAgileLock(agile, () => {
    const got = readRelease(agile, version);
    if (got.ok === false) {
      return got.reason === 'no-record' ? { ...no(`there is no release ${version}: ${got.detail}`, 'no-release'), hint: 'give --version a version a release was written for, then re-run; nothing was written' } : got;
    }
    return { ok: /** @type {const} */ (true), record: got.record, text: renderNotes(got.record) };
  });
}
