// @ts-check
// agile-convert.mjs - what converting a project Cadence 4.5.0 to 4.7.0's agile path made does: its open release becomes one epic, its unfinished
// epics and stories become backlog items, and its finished work goes to an archive inside agile/ (D-08, D-24, D-25)
// convertPlan reads the 4.5.x tree and writes nothing; the readers below are rebuilt from 4.5.1's agile-read.mjs, which is their reference
'use strict';

import { lstatSync, readFileSync, readdirSync } from 'node:fs';
import { basename, dirname, join, relative, sep } from 'node:path';
import { FRONTMATTER_RE } from './frontmatter.mjs';
import { idTokensIn, isRequirementId, sectionSpan } from './planning-files.mjs';
import { readReleaseFile } from './agile-read.mjs';
import { addItem, backlogProblem, captureItem } from './agile-backlog.mjs';
import { EPIC_FIELDS, oldCaptureNames, recordProblem } from './agile-records.mjs';
import { highestIds, renderRequirements } from './agile-carry.mjs';
import { newerRelease } from './release-decision.mjs';
import { atomicWrite, makeDir, movePath, unlinkFile, withPlanningFileLock } from './planning-store.mjs';
import { convertAgile, readState, statePath } from './project-state.mjs';
import {
  agileDeclinedFile, agileDir, agileFiledFile, agileTasksDir, backlogFile, closingDir, closingVersion, convertArchive, epic45File, epicFile, epicsDir, oldCaptureFile,
  convertListFile, projectFile, releaseFile, releasesDir, requirementsFile, story45Number, tagSafeVersion, validEpicId,
} from './agile-paths.mjs';
import { byCodeUnit } from './text-util.mjs';

/** @typedef {{from: string, to: string, unless?: string[]}} Move paths under the agile folder, `/` between their parts; a move is passed over when `unless` names a path that is there */
/** @typedef {{path: string, text: string}} Write a path under the agile folder and that file's whole new text */
/** @typedef {{epic: Record<string, any> | null, backlog: import('./agile-backlog.mjs').Backlog, requirements: string, moves: Move[], writes: Write[], stays: string[]}} Plan */
/** @typedef {{ok: false, reason: string, detail: string, hint: string}} Refusal */

/** The words a 4.5.x epic's or story's status can be. */
const STATUSES = Object.freeze(['backlog', 'in-progress', 'review', 'done']);
const SIZES = Object.freeze(['S', 'M', 'L']);

/** The heading over the highest ID of each prefix the closed releases used, in a 4.5.x requirements file. */
const EARLIER_IDS = '## Highest IDs of earlier releases';

/** Where an ID's number starts: `CAT-` of `CAT-03`, `#` of `#41`. @param {string} id */
const prefixOf = (id) => /^(.+-|#)\d+$/.exec(id)?.[1] ?? null;

/** One requirement however its number is padded: CAT-1 and CAT-01 are one key. @param {string} id */
function keyOf(id) {
  const prefix = prefixOf(id);
  return prefix === null ? id : `${prefix}${Number(id.slice(prefix.length))}`;
}

/** A frontmatter block's fields, or null when there's no block or a line that isn't one field once. @param {string} text */
function fieldsOf(text) {
  const block = FRONTMATTER_RE.exec(text)?.[1];
  if (block === undefined) return null;
  /** @type {Map<string, string>} */
  const found = new Map();
  for (const line of block.split(/\r?\n/)) {
    const at = line.indexOf(':');
    if (at < 1 || found.has(line.slice(0, at))) return null;
    found.set(line.slice(0, at), line.slice(at + 1).trim());
  }
  return found;
}

/** @param {string | undefined} value @returns {string[]} */
const listed = (value) => (value && value !== 'None' ? value.split(',').map((v) => v.trim()) : []);

/** A section's text, or null when the file doesn't have it. @param {string} text @param {string} heading */
function section(text, heading) {
  const lines = text.split(/\r?\n/);
  const { start, end } = sectionSpan(lines, heading);
  return start < 0 ? null : lines.slice(start + 1, end).join('\n').trim();
}

/** An epic's file as 4.5.1 wrote it, or null when it holds no readable status, no requirements, no Decisions section or a Done when line that isn't a bullet. @param {string} text */
function readEpic(text) {
  const f = fieldsOf(text);
  const status = /^status:[ \t]*(\S+)[ \t]*$/m.exec(FRONTMATTER_RE.exec(text)?.[1] ?? '')?.[1] ?? '';
  const requirements = listed(f?.get('requirements'));
  if (!STATUSES.includes(status) || !requirements.length || section(text, '## Decisions') === null) return null;
  // a wrapped bullet or a prose line would be lost from the item's done-when, so it refuses, as a story's Accepted when does
  const checks = (section(text, '## Done when') ?? '').split('\n').filter((l) => l.trim() !== '');
  if (!checks.every((l) => /^[-*] /.test(l))) return null;
  return { status, requirements, title: f?.get('title') ?? '', outcome: section(text, '## Outcome') ?? '', done_when: checks.map((l) => l.slice(2).trim()) };
}

/** A story's file as 4.5.1 wrote it, or null. @param {string} text */
function readStory(text) {
  const f = fieldsOf(text);
  const at = (/** @type {string} */ key) => f?.get(key) ?? '';
  const delivers = section(text, '## Delivers');
  const checks = section(text, '## Accepted when')?.split('\n').filter((l) => l.trim() !== '');
  if (!f || !delivers || !checks?.length || !checks.every((l) => l.startsWith('- '))) return null;
  if (!/^E-\d{2,}-[1-9]\d*$/.test(at('story')) || !at('title') || !SIZES.includes(at('size')) || !STATUSES.includes(at('status'))) return null;
  const requirements = listed(at('requirements'));
  if (!requirements.length || section(text, '## Result') === null) return null;
  return { id: at('story'), title: at('title'), status: at('status'), requirements, delivers, accepted_when: checks.map((l) => l.slice(2)) };
}

/**
 * A 4.5.x REQUIREMENTS.md: its requirements, the deferred ones and the earlier releases' highest IDs. `whole` is false when a line is one 4.5.1
 * wouldn't write, since rewriting the file would lose it.
 * @param {string} text
 * @returns {{title: string | null, requirements: {id: string, text: string}[], deferred: {id: string, text: string}[], earlier: string[], whole: boolean}}
 */
function readRequirements(text) {
  const lines = text.split(/\r?\n/);
  const title = /^# Requirements: (.+)$/.exec(lines[0])?.[1] ?? null;
  let whole = title !== null;
  /** @type {{id: string, text: string}[]} */
  const requirements = [];
  /** @type {{id: string, text: string}[]} */
  const deferred = [];
  const seen = new Set();
  /** @type {string[]} */
  const earlier = [];
  const prefixes = new Set();
  /** @type {string | null} */
  let part = null;
  /** @type {string | null} */
  let category = null;
  let none = false;
  for (const line of lines.slice(1)) {
    if (line.trim() === '') continue;
    if (line === '## Requirements' && part === null) part = 'held';
    else if (line === '## Deferred' && part === 'held') part = 'deferred';
    else if (line === EARLIER_IDS && part === 'deferred') part = 'earlier';
    else if (part === 'earlier') {
      const id = /^- (\S+)$/.exec(line)?.[1] ?? '';
      const prefix = isRequirementId(id) ? prefixOf(id) : null;
      if (prefix === null || prefixes.has(prefix)) whole = false;
      else { prefixes.add(prefix); earlier.push(id); }
    } else if (part === 'held' && line.startsWith('### ')) category = line.slice(4);
    else if (part === 'deferred' && line === 'None.' && !none) none = true;
    else {
      const m = /^- \*\*([^*]+)\*\*: (.+)$/.exec(line);
      if (!m || !isRequirementId(m[1]) || seen.has(keyOf(m[1])) || part === null || (part === 'held' && category === null)) {
        whole = false;
        continue;
      }
      seen.add(keyOf(m[1]));
      (part === 'held' ? requirements : deferred).push({ id: m[1], text: m[2] });
    }
  }
  return { title, requirements, deferred, earlier,
    whole: whole && (part === 'deferred' || (part === 'earlier' && earlier.length > 0)) && none !== deferred.length > 0 };
}

/** @param {string} path @returns {import('node:fs').Stats | null} */
function lstatOf(path) {
  try { return lstatSync(path); } catch { return null; }
}

const HINT = 'put it back as it was from git or your backup, or fix what the detail names, then re-run; nothing was written';

/** @param {string} reason @param {string} detail @param {string} [hint] @returns {Refusal} */
const no = (reason, detail, hint = HINT) => ({ ok: false, reason, detail, hint });

/** A plain file's text, or why it can't be read. @param {string} file @returns {{text: string} | {why: string}} */
function textOf(file) {
  const st = lstatOf(file);
  if (st === null) return { why: 'is not there' };
  if (!st.isFile()) return { why: 'is not a plain file' };
  try { return { text: readFileSync(file, 'utf8') }; } catch (e) { return { why: `can't be read (${/** @type {any} */ (e).code ?? e})` }; }
}

/** A path under the agile folder as a plan names it, `/` between the parts. @param {string} agile @param {string} file */
const under = (agile, file) => relative(agile, file).split(sep).join('/');

/** The E-NN folders in `dir`; none when it isn't there. @param {string} dir */
function epicFolders(dir) {
  try { return readdirSync(dir).filter((n) => /^E-\d{2,}$/.test(n)); } catch { return []; }
}

/** The numbers of the epic folders in `dir`. @param {string} dir */
const epicNumbers = (dir) => epicFolders(dir).map((n) => Number(n.slice(2))).filter((n) => Number.isSafeInteger(n));

/**
 * The names a conversion archives, in the order it moves them: each a folder or file of the 4.5.x tree that the new layout would read as its own,
 * and the open release's requirements file last, which the conversion then writes anew, so its text of what was delivered stays on disk.
 * @param {string} agile
 */
function archived(agile) {
  return [epicsDir, releasesDir, releaseFile, projectFile, oldCaptureFile, requirementsFile].map((home) => basename(home(agile)));
}

/** The first of these folders that is there and is a link or a file, which a move or a write would follow out of the project. @param {string[]} dirs */
const unrealFolder = (dirs) => dirs.find((d) => { const st = lstatOf(d); return st !== null && (st.isSymbolicLink() || !st.isDirectory()); });

/** Where a name archived under the agile folder lands. @param {string} agile @param {string} name */
const archivedTo = (agile, name) => under(agile, join(convertArchive(agile), name));

/**
 * What converting this 4.5.x agile project does, by reading its files and writing nothing: the one epic and the backlog, the requirements
 * text, the moves and the writes, each path under the agile folder. A file the rebuilt readers can't read, or anything that would be
 * archived unread, refuses the whole conversion naming the file.
 * @param {string} planningRoot @returns {{ok: true, plan: Plan} | Refusal}
 */
export function convertPlan(planningRoot) {
  const agile = agileDir(planningRoot);
  // a link here would have the closing moves land outside the project, and the archive move rename only the link
  const bent = unrealFolder([agile, releasesDir(agile), epicsDir(agile)]);
  if (bent !== undefined) return no('convert-agile-dir', `${bent} is not a real folder`);
  if (lstatOf(convertArchive(agile)) !== null) {
    return no('convert-archive', `${convertArchive(agile)} is already there, and the conversion archives the 4.5.x files in that folder`, 'move that folder aside, then re-run; nothing was written');
  }
  if (lstatOf(backlogFile(agile)) !== null) {
    return no('convert-in-the-way', `${backlogFile(agile)} is already there, and a 4.5.x project holds none: the conversion writes the backlog there`, 'move it out of the agile folder, then re-run; nothing was written');
  }

  // the releases folder: closed ones by name, and a close a stopped run left under way
  /** @type {string[]} */
  let names = [];
  try { names = readdirSync(releasesDir(agile)); } catch (e) {
    if (/** @type {any} */ (e).code !== 'ENOENT') return no('convert-unreadable', `${releasesDir(agile)} can't be read (${/** @type {any} */ (e).code ?? e})`);
  }
  const closings = names.map(closingVersion).filter((v) => v !== null).sort(byCodeUnit);
  if (closings.length > 1) return no('convert-unreadable', `${releasesDir(agile)} holds more than one close under way: ${closings.join(', ')}`);
  const closing = closings[0] ?? null;
  if (closing !== null && !tagSafeVersion(closing)) return no('convert-unreadable', `${closingDir(agile, closing)} is not a close of a version git would take as a tag`);
  // the close's moves skip themselves when releases/<v> is there, which would leave the open release's files at the top and overwrite its requirements
  if (closing !== null) {
    // the closing moves write into this folder, so a link would carry the open release out of the project
    const st = lstatOf(closingDir(agile, closing));
    if (st === null || st.isSymbolicLink() || !st.isDirectory()) return no('convert-agile-dir', `${closingDir(agile, closing)} is not a real folder`);
  }

  if (closing !== null && names.includes(closing)) {
    return no('convert-unreadable', `${join(releasesDir(agile), closing)} and ${closingDir(agile, closing)} are both there, so which one holds the close of ${closing} isn't known`,
      'keep the one you want and move the other aside, then re-run; nothing was written');
  }
  /** @type {{version: string, at: number, home: string}[]} */
  const homes = [];
  for (const version of names.filter((n) => !n.startsWith('.'))) {
    const home = join(releasesDir(agile), version);
    const st = lstatOf(home);
    if (!st?.isDirectory() || st.isSymbolicLink()) return no('convert-unreadable', `${home} is not a folder, and releases/ holds only closed releases`);
    homes.push({ version, at: st.mtimeMs, home });
  }
  if (closing !== null) {
    const home = closingDir(agile, closing);
    homes.push({ version: closing, at: lstatOf(home)?.mtimeMs ?? 0, home });
  }

  const hasRelease = lstatOf(releaseFile(agile)) !== null;
  const open = hasRelease && closing === null;
  if (!open && closing === null) {
    // no release is open, so what is still at the top would be archived with no word of what it holds
    const left = [requirementsFile(agile), epicsDir(agile)].find((f) => lstatOf(f) !== null);
    if (left !== undefined) return no('convert-unreadable', `${left} is there, but no release.md says which release it belongs to`);
  }

  // each closed release's requirements, oldest first, so a later release's words for one it deferred again are the ones carried
  /** @type {Map<string, {id: string, text: string}>} */
  const deferred = new Map();
  /** @type {string[]} */
  const seenIds = [];
  let top = 0;
  for (const { version, home } of homes.sort((a, b) => newerRelease(b, a))) {
    // a close left under way still has whichever of its files hadn't moved in at the top
    const stopped = version === closing;
    const file = stopped && lstatOf(requirementsFile(home)) === null ? requirementsFile(agile) : requirementsFile(home);
    const got = textOf(file);
    const read = 'text' in got ? readRequirements(got.text) : null;
    if ('why' in got || read === null || read.title === null || !read.whole) {
      return no('convert-unreadable', `${file} ${'why' in got ? got.why : "is not a requirements file the close wrote whole"}, so the IDs that release used aren't known`);
    }
    for (const q of read.requirements) deferred.delete(keyOf(q.id));
    for (const q of read.deferred) { deferred.delete(keyOf(q.id)); deferred.set(keyOf(q.id), q); }
    seenIds.push(...idTokensIn(/** @type {{text: string}} */ (got).text).filter(isRequirementId));
    for (const dir of stopped ? [epicsDir(home), epicsDir(agile)] : [epicsDir(home)]) top = Math.max(top, ...epicNumbers(dir));
  }

  /** @type {Plan['epic']} */
  let epic = null;
  /** @type {import('./agile-backlog.mjs').Backlog} */
  let backlog = { order: [], items: [] };
  /** @type {{id: string, text: string}[]} */
  let stillOpen = [...deferred.values()];

  if (open) {
    const made = openRelease(agile, top);
    if ('ok' in made) return made;
    ({ epic, backlog, stillOpen } = made);
    seenIds.push(...made.ids);
  }

  // the captures follow the release's items, as the rule moveOldCaptures applies today puts them
  const captures = oldCaptureFile(agile);
  if (lstatOf(captures) !== null) {
    const got = textOf(captures);
    if ('why' in got) return no('convert-unreadable', `${captures} ${got.why}, so its captures can't be carried`);
    for (const name of oldCaptureNames(got.text, true)) {
      const added = addItem(backlog, { ...captureItem(name), epic: '', done_when: [] });
      if ('reason' in added) return no('convert-unreadable', `${captures} holds a capture that can't be an item: ${added.detail}`);
      const bad = backlogProblem(added.backlog);
      if (bad) return no('convert-unreadable', `${captures} holds a capture that can't be an item (${bad}): ${name}`);
      backlog = added.backlog;
    }
  }

  const requirements = renderRequirements(stillOpen, highestIds(seenIds));
  const moves = movesOf(agile, closing);
  if (!Array.isArray(moves)) return moves;
  /** @type {Write[]} */
  const writes = [];
  if (epic !== null) writes.push({ path: under(agile, epicFile(agile, epic.id)), text: `${JSON.stringify(epic, null, 2)}\n` });
  if (backlog.items.length) writes.push({ path: under(agile, backlogFile(agile)), text: `${JSON.stringify(backlog, null, 2)}\n` });
  writes.push({ path: under(agile, requirementsFile(agile)), text: requirements });
  const stays = [agileTasksDir, agileFiledFile, agileDeclinedFile].map((home) => home(agile)).filter((f) => lstatOf(f) !== null).map((f) => basename(f));
  return { ok: true, plan: { epic, backlog, requirements, moves, writes, stays } };
}

/**
 * The open release: its one epic, an item for each unfinished epic and story, and the requirements still open. Every epic release.md lists is
 * read, and a story of each unfinished one.
 * @param {string} agile @param {number} top the highest epic number any closed release used
 * @returns {{epic: Record<string, any>, backlog: import('./agile-backlog.mjs').Backlog, stillOpen: {id: string, text: string}[], ids: string[]} | Refusal}
 */
function openRelease(agile, top) {
  const releaseText = textOf(releaseFile(agile));
  const release = 'text' in releaseText ? readReleaseFile(releaseText.text) : null;
  if (release === null) return no('convert-unreadable', `${releaseFile(agile)} ${'why' in releaseText ? releaseText.why : 'is not a release file 4.5.1 wrote'}`);
  const listedIds = new Set(release.epics.map((e) => e.id));
  // an epic folder release.md doesn't list would be archived as if finished, unread
  const unlisted = epicFolders(epicsDir(agile)).find((id) => !listedIds.has(id));
  if (unlisted !== undefined) return no('convert-unreadable', `${join(epicsDir(agile), unlisted)} is there, but ${releaseFile(agile)} doesn't list it`);
  const numbers = [top, ...epicNumbers(epicsDir(agile)), ...release.epics.map((e) => Number(e.id.slice(2)))];
  const next = Math.max(...numbers) + 1;
  if (!Number.isSafeInteger(next)) return no('convert-unreadable', `${releaseFile(agile)} names an epic number too large to count past`);
  const epicId = `E-${String(next).padStart(2, '0')}`;

  /** @type {import('./agile-backlog.mjs').Backlog} */
  let backlog = { order: [], items: [] };
  /** @type {(file: string, fields: {name: string, done_when: string[], outcome: string, requirements: string[]}) => Refusal | null} */
  const add = (file, fields) => {
    const added = addItem(backlog, { ...fields, epic: epicId });
    if ('reason' in added) return no('convert-unreadable', `${file}: ${added.detail}`);
    const bad = backlogProblem(added.backlog);
    if (bad) return no('convert-unreadable', `${file} can't be an item (${bad})`);
    backlog = added.backlog;
    return null;
  };
  const doneKeys = new Set();
  for (const { id, name } of release.epics) {
    const file = epic45File(agile, id);
    const got = textOf(file);
    const epic = 'text' in got ? readEpic(got.text) : null;
    if (epic === null) return no('convert-unreadable', `${file} ${'why' in got ? got.why : 'is not an epic file 4.5.1 wrote (it needs a status, a requirements line, a "## Decisions" section and only bullets under "## Done when")'}`);
    if (epic.status === 'done') for (const r of epic.requirements) doneKeys.add(keyOf(r));
    // a story is read under every epic, since one not done under a done epic is unfinished work
    /** @type {string[]} */
    let files = [];
    try { files = readdirSync(join(epicsDir(agile), id)); } catch (e) { return no('convert-unreadable', `${join(epicsDir(agile), id)} can't be read (${/** @type {any} */ (e).code ?? e})`); }
    const stories = files.flatMap((f) => { const n = story45Number(id, f); return n === null ? [] : [{ f, n }]; }).sort((a, b) => a.n - b.n);
    // an epic already cut into stories is carried by its unfinished stories alone: its own item would bring back the done ones' work too
    if (epic.status !== 'done' && !stories.length) {
      const refused = add(file, { name: epic.title || name, done_when: epic.done_when, outcome: epic.outcome, requirements: epic.requirements });
      if (refused) return refused;
    }
    for (const { f, n } of stories) {
      const storyFile = join(epicsDir(agile), id, f);
      const read = textOf(storyFile);
      const story = 'text' in read ? readStory(read.text) : null;
      if (story === null || story.id !== `${id}-${n}`) return no('convert-unreadable', `${storyFile} ${'why' in read ? read.why : 'is not a story file 4.5.1 wrote'}`);
      if (story.status === 'done') continue;
      const refusedStory = add(storyFile, { name: story.title, done_when: story.accepted_when, outcome: story.delivers, requirements: story.requirements });
      if (refusedStory) return refusedStory;
    }
  }

  const reqFile = requirementsFile(agile);
  const reqText = textOf(reqFile);
  const held = 'text' in reqText ? readRequirements(reqText.text) : null;
  if (held === null || held.title === null || !held.whole) {
    return no('convert-unreadable', `${reqFile} ${'why' in reqText ? reqText.why : 'is not a requirements file 4.5.1 wrote whole, so what is still open in it is not known'}`);
  }
  // a requirement a done epic lists stays open when an item built from the release still names it
  const named = new Set(backlog.items.flatMap((it) => it.requirements.map(keyOf)));
  /** @type {Map<string, {id: string, text: string}>} */
  const open = new Map();
  for (const q of [...held.requirements, ...held.deferred]) {
    if ((!doneKeys.has(keyOf(q.id)) || named.has(keyOf(q.id))) && !open.has(keyOf(q.id))) open.set(keyOf(q.id), q);
  }

  const goal = section(/** @type {{text: string}} */ (releaseText).text, '## Goal') ?? '';
  const epic = { id: epicId, name: release.title, outcome: goal, status: 'open', requirements: [...new Set(backlog.items.flatMap((it) => it.requirements))], spine_decisions: [], source: '' };
  const wrong = recordProblem(epic, EPIC_FIELDS);
  if (wrong) return no('convert-unreadable', `${releaseFile(agile)} makes an epic that ${wrong}`);
  return { epic, backlog, stillOpen: [...open.values()], ids: idTokensIn(/** @type {{text: string}} */ (reqText).text).filter(isRequirementId) };
}

/** The files a close moves into its folder, in the order 4.5.1 moves them. @param {string} agile */
export const closeFiles = (agile) => [epicsDir, requirementsFile, releaseFile].map((home) => basename(home(agile)));

/**
 * The moves that finish a close under way: each of `files` into the close's folder, then the folder renamed to the version, the one rename
 * that closes it. The rename is the last move, so either place it ends means the files are all in.
 * @param {string} agile @param {string} version @param {string[]} files @returns {Move[]}
 */
function closingMoves(agile, version, files) {
  const folder = under(agile, closingDir(agile, version));
  const home = under(agile, join(releasesDir(agile), version));
  const unless = [home, archivedTo(agile, home)];
  return [...files.map((name) => ({ from: name, to: `${folder}/${name}`, unless })), { from: folder, to: home, unless: [archivedTo(agile, home)] }];
}

/**
 * Every move a conversion makes, in order: a stopped close finished first, then each name the 4.5.x tree has goes to the archive. A close
 * under way takes `epics`, `REQUIREMENTS.md` and `release.md` into its folder, so those aren't at the top by the time the archive moves.
 * @param {string} agile @param {string | null} closing @returns {Move[] | Refusal}
 */
function movesOf(agile, closing) {
  /** @type {Move[]} */
  const moves = [];
  /** @type {string[]} */
  let into = [];
  if (closing !== null) {
    into = closeFiles(agile).filter((name) => lstatOf(join(agile, name)) !== null);
    const twin = into.find((name) => lstatOf(join(closingDir(agile, closing), name)) !== null);
    if (twin !== undefined) return no('convert-unreadable', `${twin} is both at the top of ${agile} and in ${closingDir(agile, closing)}`, 'keep the one you want and move the other aside, then re-run; nothing was written');
    moves.push(...closingMoves(agile, closing, into));
  }
  for (const name of archived(agile)) {
    if (!into.includes(name) && lstatOf(join(agile, name)) !== null) moves.push({ from: name, to: archivedTo(agile, name) });
  }
  return moves;
}

// ---------------------------------------------------------------------------------------------------------------------
// carrying it out: the list goes down before the first change, then the moves and the writes, then the marker, and the list is dropped last (D-08, D-23)

/** The list's shape: what the plan holds that a later run needs, so a run that finishes a stopped one reads no file the first run moved or rewrote. */
const LIST_KEYS = ['convert', 'epic', 'items', 'moves', 'writes'];

/** @typedef {{convert: 1, epic: string | null, items: number, moves: Move[], writes: Write[]}} List */

/** @param {Plan} plan @returns {List} */
const listOf = (plan) => ({ convert: 1, epic: plan.epic?.id ?? null, items: plan.backlog.items.length, moves: plan.moves, writes: plan.writes });

const isObj = (/** @type {unknown} */ v) => typeof v === 'object' && v !== null && !Array.isArray(v);

/**
 * Is this move one a conversion writes? Each is rebuilt from the names it carries, so a list naming anything else is refused.
 * @param {string} agile @param {unknown} m
 */
function knownMove(agile, m) {
  if (!isObj(m)) return false;
  const same = (/** @type {Move} */ x) => JSON.stringify(x) === JSON.stringify(m);
  if (archived(agile).some((name) => same({ from: name, to: archivedTo(agile, name) }))) return true;
  const prefix = under(agile, closingDir(agile, ''));
  const { from, to } = /** @type {Record<string, unknown>} */ (m);
  const named = [to, from].find((p) => typeof p === 'string' && p.startsWith(prefix));
  const version = typeof named === 'string' ? named.slice(prefix.length).split('/')[0] : null;
  return version !== null && tagSafeVersion(version) && closingMoves(agile, version, closeFiles(agile)).some(same);
}

/**
 * Why a list read from disk isn't one a conversion wrote, or null.
 * @param {string} agile @param {unknown} rec
 */
function listProblem(agile, rec) {
  if (!isObj(rec)) return 'is not a JSON object';
  const r = /** @type {Record<string, any>} */ (rec);
  if (Object.keys(r).length !== LIST_KEYS.length || !LIST_KEYS.every((k) => k in r) || r.convert !== 1) return 'is not a list a conversion wrote';
  if (r.epic !== null && !validEpicId(r.epic)) return `names ${JSON.stringify(r.epic)} as its epic`;
  if (!Number.isSafeInteger(r.items) || r.items < 0) return 'holds a count of items that is no count';
  if (!Array.isArray(r.moves)) return 'holds no list of moves';
  const bad = r.moves.find((m) => !knownMove(agile, m));
  if (bad !== undefined) return `names the move ${JSON.stringify(bad)}, which no conversion makes`;
  const epic = r.epic === null ? [] : [under(agile, epicFile(agile, r.epic))];
  const allowed = [...epic, under(agile, backlogFile(agile)), under(agile, requirementsFile(agile))];
  if (!Array.isArray(r.writes)) return 'holds no list of writes';
  const wrong = r.writes.find((w) => !isObj(w) || Object.keys(w).length !== 2 || typeof w.text !== 'string' || !allowed.includes(w.path));
  if (wrong !== undefined) return `names the write ${JSON.stringify(wrong?.path ?? wrong)}, which no conversion makes`;
  return null;
}

/**
 * The list a stopped conversion left, read as a record another run wrote. `missing` when it's gone.
 * @param {string} planningRoot @returns {{value: List} | {missing: true} | Refusal}
 */
function readList(planningRoot) {
  const file = convertListFile(planningRoot);
  const refused = (/** @type {string} */ why) => no('convert-list', `${file} ${why}, so what the stopped conversion still has to do isn't known`,
    `put it back from your backup, or finish the conversion by hand into ${convertArchive(agileDir(planningRoot))} and remove it, then re-run; nothing was moved`);
  const st = lstatOf(file);
  if (st === null) return { missing: true };
  if (!st.isFile()) return refused('is not a plain file');
  /** @type {unknown} */
  let rec;
  try { rec = JSON.parse(readFileSync(file, 'utf8')); } catch (e) {
    if (/** @type {any} */ (e).code === 'ENOENT') return { missing: true };
    return refused(`isn't JSON (${e instanceof Error ? e.message : e})`);
  }
  const bad = listProblem(agileDir(planningRoot), rec);
  return bad === null ? { value: /** @type {List} */ (rec) } : refused(bad);
}

/** The list goes down whole before the first change. @param {string} planningRoot @param {Plan} plan */
export function holdList(planningRoot, plan) {
  atomicWrite(convertListFile(planningRoot), `${JSON.stringify(listOf(plan), null, 2)}\n`);
}

/**
 * One move, passed over when it was made already: its destination is there, or its source isn't, or a path it names as the sign of its close is there.
 * @param {string} planningRoot @param {Move} move
 */
export function applyMove(planningRoot, move) {
  const agile = agileDir(planningRoot);
  const from = join(agile, move.from);
  const to = join(agile, move.to);
  if ((move.unless ?? []).some((p) => lstatOf(join(agile, p)) !== null) || lstatOf(from) === null || lstatOf(to) !== null) return;
  makeDir(dirname(to));
  movePath(from, to);
}

/** One write, the same text each time it runs. @param {string} planningRoot @param {Write} write */
export function applyWrite(planningRoot, write) {
  const file = join(agileDir(planningRoot), write.path);
  makeDir(dirname(file));
  atomicWrite(file, write.text);
}

/** Remove the list, which another run finishing the same conversion may have done first. @param {string} planningRoot */
export function dropList(planningRoot) {
  try { unlinkFile(convertListFile(planningRoot)); } catch (e) { if (/** @type {any} */ (e).code !== 'ENOENT') throw e; }
}

/**
 * What a run does here, judged from the state file and the list, or why it can't. Nothing is written.
 * `convert` a project the 4.5.x agile path made, `resume` one whose list a stopped run left, `drop` one marked whose list was left behind.
 * @param {string} planningRoot @returns {{action: 'convert' | 'resume' | 'drop'} | Refusal}
 */
function decide(planningRoot) {
  const state = readState(planningRoot);
  const gone = 'nothing was written';
  if (state.kind === 'absent') return no('no-state', `${statePath(planningRoot)} is not there, so ${planningRoot} holds no project the 4.5.x agile path made`, `nothing to convert; ${gone}`);
  if (state.kind === 'valid') {
    return no('old-path', `${statePath(planningRoot)} holds an old-path state, and a conversion takes only a project the 4.5.x agile path made`,
      `a project the old path made takes a switch, which /cad-agile offers; ${gone}`);
  }
  const listed = lstatOf(convertListFile(planningRoot)) !== null;
  if (state.reason === 'agile-needs-converting') return { action: listed ? 'resume' : 'convert' };
  if (state.reason === 'agile-path') {
    return listed ? { action: 'drop' } : no('already-converted', `${planningRoot} is on the agile path already, and a conversion happens once`, `nothing to convert; ${gone}`);
  }
  return no('state-invalid', `${statePath(planningRoot)}: ${state.reason} - ${state.detail}`, `a project a conversion takes has the 4.5.x agile marker; ${gone}`);
}

/**
 * The moves, the writes and then the marker of a list, each passed over where it was made, and the list dropped last.
 * @param {string} planningRoot @param {List} list @param {boolean} finished
 */
function proceed(planningRoot, list, finished) {
  const agile = agileDir(planningRoot);
  // a stopped run replays the list, so a link planted since the plan checked these would take a move or the epic's write outside the project
  /** @type {string[]} */
  let names = [];
  try { names = readdirSync(releasesDir(agile)); } catch { /* no releases folder */ }
  const bent = unrealFolder([agile, releasesDir(agile), epicsDir(agile), convertArchive(agile), ...names.filter((n) => closingVersion(n) !== null).map((n) => join(releasesDir(agile), n))]);
  if (bent !== undefined) {
    return no('convert-agile-dir', `${bent} is not a real folder`, 'put a real folder back where the detail names, or move the link aside, then re-run, which finishes the conversion; the list is kept and this run moved nothing');
  }
  for (const move of list.moves) applyMove(planningRoot, move);
  for (const write of list.writes) applyWrite(planningRoot, write);
  // the marker goes last, so until it does every other command still refuses the project and no command reads a half-converted tree
  const marked = convertAgile(planningRoot);
  if (marked.ok === false) {
    return no('convert-marker', `${statePath(planningRoot)}: ${marked.detail}`, 'fix the cause the detail names, then re-run, which finishes the conversion; the list is kept');
  }
  dropList(planningRoot);
  return answerOf(agile, list, finished);
}

/** @param {string} agile @param {List} list @param {boolean} finished */
function answerOf(agile, list, finished) {
  const prefix = `${under(agile, convertArchive(agile))}/`;
  return { ok: /** @type {const} */ (true), epic: list.epic, items: list.items, archived: list.moves.filter((m) => m.to.startsWith(prefix)).map((m) => m.from),
    archive: convertArchive(agile), ...(finished ? { finished: /** @type {const} */ (true) } : {}) };
}

/**
 * Convert a project the 4.5.x agile path made, once, under the conversion's own lock: the plan is worked out from the tree, the list goes
 * down, then the moves and the writes, then the marker, then the list is dropped. A list a stopped run left is finished, judging nothing again.
 * @param {string} planningRoot
 * @returns {{ok: true, epic: string | null, items: number, archived: string[], archive: string, finished?: true} | Refusal}
 */
export function runConversion(planningRoot) {
  const first = decide(planningRoot);
  if ('ok' in first) return first;
  const run = withPlanningFileLock(convertListFile(planningRoot), () => {
    // judged again under the lock, since the run that held it may have finished this
    const now = decide(planningRoot);
    if ('ok' in now) return now;
    if (now.action === 'convert') {
      const planned = convertPlan(planningRoot);
      if (planned.ok === false) return planned;
      // checked before the list goes down, since a list the next run would refuse leaves a project nothing can finish
      const bad = listProblem(agileDir(planningRoot), JSON.parse(JSON.stringify(listOf(planned.plan))));
      if (bad !== null) return no('convert-list', `the conversion planned a list that ${bad}`, 'nothing was written');
      holdList(planningRoot, planned.plan);
    }
    const held = readList(planningRoot);
    if ('ok' in held) return held;
    if ('missing' in held) return no('convert-list', `${convertListFile(planningRoot)} is gone, which another run finishing the conversion drops`, 'run again; nothing was written');
    if (now.action === 'drop') {
      dropList(planningRoot);
      return answerOf(agileDir(planningRoot), held.value, true);
    }
    return proceed(planningRoot, held.value, now.action === 'resume');
  }, 'convert-locked');
  return run.ok === false
    ? no('convert-locked', run.detail, 'another conversion is moving this project - let it finish, or if none is running re-run in a moment; nothing was written by this run')
    : run.value;
}

/**
 * A project already on the agile path whose conversion stopped between its marker and the drop of its list: drop it, so a start leaves nothing behind.
 * A list that isn't one a conversion wrote is refused by name.
 * @param {string} planningRoot @returns {{ok: true} | Refusal}
 */
export function finishConverted(planningRoot) {
  if (lstatOf(convertListFile(planningRoot)) === null) return { ok: true };
  const run = withPlanningFileLock(convertListFile(planningRoot), () => {
    const held = readList(planningRoot);
    if ('ok' in held) return held;
    if ('value' in held) dropList(planningRoot);
    return { ok: /** @type {const} */ (true) };
  }, 'convert-locked');
  return run.ok === false ? no('convert-locked', run.detail, 'another conversion is finishing this project - re-run in a moment; nothing was written by this run') : run.value;
}
