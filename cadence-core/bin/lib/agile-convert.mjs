// @ts-check
// agile-convert.mjs - what converting a project Cadence 4.5.0 to 4.7.0's agile path made does: its open release becomes one epic, its unfinished
// epics and stories become backlog items, and its finished work goes to an archive inside agile/ (D-08, D-24, D-25)
// convertPlan reads the 4.5.x tree and writes nothing; the readers below are rebuilt from 4.5.1's agile-read.mjs, which is their reference
'use strict';

import { lstatSync, readFileSync, readdirSync } from 'node:fs';
import { basename, join, relative, sep } from 'node:path';
import { FRONTMATTER_RE } from './frontmatter.mjs';
import { idTokensIn, isRequirementId, sectionSpan } from './planning-files.mjs';
import { readReleaseFile } from './agile-read.mjs';
import { addItem, backlogProblem } from './agile-backlog.mjs';
import { EPIC_FIELDS, oldCaptureNames, recordProblem } from './agile-records.mjs';
import { highestIds, renderRequirements } from './agile-carry.mjs';
import { newerRelease } from './release-decision.mjs';
import {
  agileDeclinedFile, agileDir, agileFiledFile, agileTasksDir, backlogFile, closingDir, closingVersion, convertArchive, epicFile, epicsDir, oldCaptureFile,
  projectFile, releaseFile, releasesDir, requirementsFile, tagSafeVersion,
} from './agile-paths.mjs';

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

/** The bullets of a section, each without its marker. @param {string} text @param {string} heading */
const bullets = (text, heading) => (section(text, heading) ?? '').split('\n').filter((l) => /^[-*] /.test(l)).map((l) => l.slice(2).trim());

/** An epic's file as 4.5.1 wrote it, or null when it holds no readable status, no requirements or no Decisions section. @param {string} text */
function readEpic(text) {
  const f = fieldsOf(text);
  const status = /^status:[ \t]*(\S+)[ \t]*$/m.exec(FRONTMATTER_RE.exec(text)?.[1] ?? '')?.[1] ?? '';
  const requirements = listed(f?.get('requirements'));
  if (!STATUSES.includes(status) || !requirements.length || section(text, '## Decisions') === null) return null;
  return { status, requirements, title: f?.get('title') ?? '', outcome: section(text, '## Outcome') ?? '', done_when: bullets(text, '## Done when') };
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
      if (!m || !isRequirementId(m[1]) || seen.has(m[1]) || part === null || (part === 'held' && category === null)) {
        whole = false;
        continue;
      }
      seen.add(m[1]);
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
 * The names a conversion archives, in the order it moves them: each a folder or file of the 4.5.x tree that the new layout would read as its own.
 * @param {string} agile
 */
function archived(agile) {
  return [epicsDir, releasesDir, releaseFile, projectFile, oldCaptureFile].map((home) => basename(home(agile)));
}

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
  const root = lstatOf(agile);
  if (root !== null && (root.isSymbolicLink() || !root.isDirectory())) return no('convert-agile-dir', `${agile} is not a real folder`);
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
  const closings = names.map(closingVersion).filter((v) => v !== null).sort();
  if (closings.length > 1) return no('convert-unreadable', `${releasesDir(agile)} holds more than one close under way: ${closings.join(', ')}`);
  const closing = closings[0] ?? null;
  if (closing !== null && !tagSafeVersion(closing)) return no('convert-unreadable', `${closingDir(agile, closing)} is not a close of a version git would take as a tag`);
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
    for (const name of oldCaptureNames(got.text)) {
      const added = addItem(backlog, { name, epic: '', done_when: [] });
      if ('reason' in added) return no('convert-unreadable', `${captures} holds a capture that can't be an item: ${added.detail}`);
      const bad = backlogProblem(added.backlog);
      if (bad) return no('convert-unreadable', `${captures} holds a capture that can't be an item (${bad}): ${name}`);
      backlog = added.backlog;
    }
  }

  const requirements = renderRequirements(stillOpen, highestIds(seenIds));
  const moves = movesOf(agile, closing);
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
    const file = join(epicsDir(agile), id, 'epic.md');
    const got = textOf(file);
    const epic = 'text' in got ? readEpic(got.text) : null;
    if (epic === null) return no('convert-unreadable', `${file} ${'why' in got ? got.why : 'is not an epic file 4.5.1 wrote (it needs a status, a requirements line and a "## Decisions" section)'}`);
    if (epic.status === 'done') {
      for (const r of epic.requirements) doneKeys.add(keyOf(r));
      continue;
    }
    const refused = add(file, { name: epic.title || name, done_when: epic.done_when, outcome: epic.outcome, requirements: epic.requirements });
    if (refused) return refused;
    /** @type {string[]} */
    let files = [];
    try { files = readdirSync(join(epicsDir(agile), id)); } catch (e) { return no('convert-unreadable', `${join(epicsDir(agile), id)} can't be read (${/** @type {any} */ (e).code ?? e})`); }
    const stories = files.map((f) => ({ f, n: Number(new RegExp(`^${id}-([1-9]\\d*)\\.md$`).exec(f)?.[1]) })).filter((s) => Number.isSafeInteger(s.n)).sort((a, b) => a.n - b.n);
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
  /** @type {Map<string, {id: string, text: string}>} */
  const open = new Map();
  for (const q of [...held.requirements, ...held.deferred]) if (!doneKeys.has(keyOf(q.id)) && !open.has(keyOf(q.id))) open.set(keyOf(q.id), q);

  const goal = section(/** @type {{text: string}} */ (releaseText).text, '## Goal') ?? '';
  const epic = { id: epicId, name: release.title, outcome: goal, status: 'open', requirements: [...new Set(backlog.items.flatMap((it) => it.requirements))], spine_decisions: [], source: '' };
  const wrong = recordProblem(epic, EPIC_FIELDS);
  if (wrong) return no('convert-unreadable', `${releaseFile(agile)} makes an epic that ${wrong}`);
  return { epic, backlog, stillOpen: [...open.values()], ids: idTokensIn(/** @type {{text: string}} */ (reqText).text).filter(isRequirementId) };
}

/**
 * Every move a conversion makes, in order: a stopped close finished first, then each name the 4.5.x tree has goes to the archive. A close
 * under way takes `epics`, `REQUIREMENTS.md` and `release.md` into its folder, so those aren't at the top by the time the archive moves.
 * @param {string} agile @param {string | null} closing @returns {Move[]}
 */
function movesOf(agile, closing) {
  /** @type {Move[]} */
  const moves = [];
  const into = new Set();
  if (closing !== null) {
    const folder = under(agile, closingDir(agile, closing));
    const home = under(agile, join(releasesDir(agile), closing));
    // the close's last move is the rename, so either place means its files are all in
    const unless = [home, archivedTo(agile, home)];
    for (const file of [epicsDir, requirementsFile, releaseFile].map((h) => h(agile)).filter((f) => lstatOf(f) !== null)) {
      into.add(basename(file));
      moves.push({ from: under(agile, file), to: `${folder}/${basename(file)}`, unless });
    }
    moves.push({ from: folder, to: home, unless: [archivedTo(agile, home)] });
  }
  for (const name of archived(agile)) {
    if (!into.has(name) && lstatOf(join(agile, name)) !== null) moves.push({ from: name, to: archivedTo(agile, name) });
  }
  return moves;
}
