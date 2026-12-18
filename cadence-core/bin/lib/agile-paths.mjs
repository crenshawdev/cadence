// @ts-check
// agile-paths.mjs - the one place that spells where the agile path keeps its files, so a planning store can move them later
// pure: a planning root in, a path out, except storyRecordsDirs, which lists folders and gitJournalFile, which reads the file system for the git folder
'use strict';

import { createHash } from 'node:crypto';
import { lstatSync, readFileSync, readdirSync, realpathSync, statSync } from 'node:fs';
import { basename, dirname, join, relative, resolve, sep } from 'node:path';
import { byCodeUnit } from './text-util.mjs';

const AGILE_DIR = 'agile';

/** What an old-path project keeps at the top of its planning folder; any one of them means the old path owns it. */
export const OLD_PATH = Object.freeze(['PROJECT.md', 'REQUIREMENTS.md', 'ROADMAP.md', 'STATE.md', 'phases']);

/** The old path's own names at the top of its planning folder, which a switch archives; a name not here isn't Cadence's to move. */
export const OLD_PATH_ARCHIVED = Object.freeze([...OLD_PATH, 'CAPTURE.md', 'ARCHIVE.md', 'state.json', 'tasks', 'spikes', 'debug', 'research']);

/** Every path a switch moves, one a line, written before its first move, so a run stopped partway is finished by the next. @param {string} planningRoot */
export function switchListFile(planningRoot) {
  return join(planningRoot, 'agile.switch');
}

/** Where a switch puts the old path's files, names and layout unchanged. @param {string} planningRoot */
export function oldPathArchive(planningRoot) {
  return join(planningRoot, '_archive-old-path');
}

/** Every move and write a conversion makes, worked out before its first, so a run stopped partway is finished by the next. @param {string} planningRoot */
export function convertListFile(planningRoot) {
  return join(planningRoot, 'agile.convert');
}

/** Where a conversion puts the 4.5.x files it archives, names and layout unchanged. Inside the agile folder, and no top-level `_archive-*` folder, which `oldPathName` reads as the old path's. @param {string} agile */
export function convertArchive(agile) {
  return join(agile, '_archive-4.5');
}

/** A 4.5.x epic's markdown file, which only a conversion reads. @param {string} agile @param {string} epic */
export function epic45File(agile, epic) {
  return join(epicsDir(agile), epic, 'epic.md');
}

/** The number a 4.5.x story file's name carries under its epic's folder, or null when the name isn't one. @param {string} epic @param {string} name */
export function story45Number(epic, name) {
  const n = Number(new RegExp(`^${epic}-([1-9]\\d*)\\.md$`).exec(name)?.[1]);
  return Number.isSafeInteger(n) ? n : null;
}

/** @param {string} planningRoot */
export function agileDir(planningRoot) {
  return join(planningRoot, AGILE_DIR);
}

/** Where one start builds the files before a rename puts them in place; the pid keeps two starts apart. @param {string} planningRoot */
export function buildDir(planningRoot, pid = process.pid) {
  return join(planningRoot, `${AGILE_DIR}.new.${pid}`);
}

/** The pid a build folder's name carries, or null when the name isn't one. @param {string} name */
export function buildPid(name) {
  const m = new RegExp(`^${AGILE_DIR}\\.new\\.(\\d+)$`).exec(name);
  return m ? Number(m[1]) : null;
}

/** Where each task's own folder goes. @param {string} agile */
export function agileTasksDir(agile) {
  return join(agile, 'tasks');
}

/** The findings this project's reviews filed as issues. @param {string} agile */
export function agileFiledFile(agile) {
  return join(agile, 'filed.md');
}

/** The findings its reviews raised and the user said no to. @param {string} agile */
export function agileDeclinedFile(agile) {
  return join(agile, 'declined.md');
}

/** The release's requirements and the deferred ones, inside whichever agile folder is being read or built. @param {string} agile */
export function requirementsFile(agile) {
  return join(agile, 'REQUIREMENTS.md');
}

/** What the project is and its constraints, inside whichever agile folder is being read or built. @param {string} agile */
export function projectFile(agile) {
  return join(agile, 'project.md');
}

/** The standing rules, a JSON record only `sprint promote` writes, inside whichever agile folder is being read or built. It is never `PROJECT.md`, which `judge` reads as an old-path project (D-12). @param {string} agile */
export function rulesFile(agile) {
  return join(agile, 'rules.json');
}

/** The release's own file, inside whichever agile folder is being read or built. @param {string} agile */
export function releaseFile(agile) {
  return join(agile, 'release.md');
}

/** Where each closed release's files go, a folder per version. @param {string} agile */
export function releasesDir(agile) {
  return join(agile, 'releases');
}

/** A release's record, the JSON its notes are rendered from (D-11). @param {string} agile @param {string} version */
export function releaseRecord(agile, version) {
  return join(releasesDir(agile), version, 'release.json');
}

/** A close's own folder while its files move in, renamed to the version once they all have. @param {string} agile @param {string} version */
export function closingDir(agile, version) {
  return join(releasesDir(agile), `${CLOSING}${version}`);
}

const CLOSING = '.closing-';

/** A version is a folder name and a tag, so it holds nothing a path or git would read as more, nor what git refuses in a tag. */
const VERSION = /^[0-9A-Za-z][0-9A-Za-z._+-]{0,63}$/;

/** @param {string} v */
export function tagSafeVersion(v) {
  return VERSION.test(v) && !v.includes('..') && !v.endsWith('.') && !v.endsWith('.lock');
}

/** The version a close's folder name carries, or null when the name isn't one. @param {string} name */
export function closingVersion(name) {
  return name.startsWith(CLOSING) && name.length > CLOSING.length ? name.slice(CLOSING.length) : null;
}

// --- the records: D-06's layout and D-11's ID rules, the one place either is spelled ---

const STORY_ID = /^ST-([1-9]\d*)$/;
const ITEM_ID = /^BL-([1-9]\d*)$/;
const EPIC_ID = /^E-\d{2,}$/;
const SPRINT_NUMBER = /^[1-9]\d*$/;

/** @param {unknown} id a story ID is ST- and a positive integer with no leading zero */
export function validStoryId(id) {
  return typeof id === 'string' && STORY_ID.test(id);
}

/** @param {unknown} id a backlog item's ID is BL- and a positive integer with no leading zero (D-11) */
export function validItemId(id) {
  return typeof id === 'string' && ITEM_ID.test(id);
}

/** The ID of the nth backlog item, the counter's one spelling. @param {number} n */
export function itemId(n) {
  return `BL-${n}`;
}

/** The number a backlog item's ID carries, or null when it isn't one. @param {string} id */
export function itemIdNumber(id) {
  const m = typeof id === 'string' ? ITEM_ID.exec(id) : null;
  return m ? Number(m[1]) : null;
}

/** @param {unknown} id an epic ID is E- and two or more digits */
export function validEpicId(id) {
  return typeof id === 'string' && EPIC_ID.test(id);
}

/** @param {unknown} n a sprint number is a positive integer with no leading zero, spelled or counted */
export function validSprintNumber(n) {
  return (typeof n === 'string' || typeof n === 'number') && SPRINT_NUMBER.test(String(n)) && Number.isSafeInteger(Number(n));
}

/** The story ID a record's file name carries, or null when the name isn't one. @param {string} name */
export function storyIdOfFile(name) {
  return name.endsWith(RECORD) && validStoryId(name.slice(0, -RECORD.length)) ? name.slice(0, -RECORD.length) : null;
}

/** The sprint number a sprint folder's name carries, or null when the name isn't one. @param {string} name */
export function sprintNumberOfDir(name) {
  return validSprintNumber(name) && String(Number(name)) === name ? Number(name) : null;
}

/** The ID of the nth story, the counter's one spelling. @param {number} n */
export function storyId(n) {
  return `ST-${n}`;
}

/** The number a story ID carries, or null when it isn't one. @param {string} id */
export function storyIdNumber(id) {
  const m = typeof id === 'string' ? STORY_ID.exec(id) : null;
  return m ? Number(m[1]) : null;
}

const RECORD = '.json';

/** Where every story's record sits, one file each, standalone or in an epic. @param {string} agile */
export function storiesDir(agile) {
  return join(agile, 'stories');
}

/** A story's record. @param {string} agile @param {string} story */
export function storyRecord(agile, story) {
  return join(storiesDir(agile), `${story}${RECORD}`);
}

/** The one ordered backlog and its rough items, inside whichever agile folder is being read or built. @param {string} agile */
export function backlogFile(agile) {
  return join(agile, `backlog${RECORD}`);
}

/** The capture file Cadence 4.5.0 and 4.5.1 kept on the agile path; the first backlog show, add, move or cut moves what's in it and removes it. The only spelling of that name. @param {string} agile */
export function oldCaptureFile(agile) {
  return join(agile, 'backlog.md');
}

/** The redo journal a locked write that spans files leaves while it runs, where no git folder holds it (`gitJournalFile`); the next locked call finishes it. A git working tree with its git folder inside it writes one here too, but a locked call refuses it there and never replays it (`gitTreeWithoutJournal`). @param {string} agile */
export function pendingFile(agile) {
  return join(agile, `pending${RECORD}`);
}

const INSIDE = Symbol('git folder inside its working tree');

/** What a `.git` entry names for the working tree holding it: its git folder, `INSIDE` when that folder lies in the tree itself, or null when it names none. @param {string} holder the folder holding the entry @returns {string | null | typeof INSIDE} */
function gitFolderOf(holder) {
  const entry = join(holder, '.git');
  // a folder inside the working tree is one a commit can put files in
  const placed = (folder) => {
    const [real, tree] = [realpathSync(folder), realpathSync(holder)];
    return real === tree || real.startsWith(`${tree}${sep}`) ? INSIDE : folder;
  };
  try {
    if (lstatSync(entry).isDirectory()) return entry;
    if (statSync(entry).isDirectory()) return placed(entry);
    // git strips every trailing CR and LF from the file and keeps a newline inside the folder's name
    const text = readFileSync(entry, 'utf8').replace(/[\r\n]+$/, '');
    if (!text.startsWith('gitdir: ') || text.length === 'gitdir: '.length) return null;
    const folder = resolve(holder, text.slice('gitdir: '.length));
    return statSync(folder).isDirectory() ? placed(folder) : null;
  } catch {
    return null;
  }
}

/**
 * Walks up from the agile folder for the git folder that holds its journal, and for a git working tree whose own git folder lies inside it.
 * The first `.git` that names a git folder outside its tree is used; one that is unreadable, malformed or names a folder inside its own tree is skipped for an enclosing one.
 * @param {string} agile @returns {{journal: string | null, inside: boolean}}
 */
function journalPlace(agile) {
  const start = resolve(agile);
  let inside = false;
  for (let at = start; ; at = dirname(at)) {
    const git = gitFolderOf(at);
    if (git === INSIDE) inside = true;
    else if (git !== null) {
      const place = relative(at, start).split(sep).join('/');
      return { journal: join(git, `cadence-agile-journal-${createHash('sha256').update(place).digest('hex').slice(0, 16)}${RECORD}`), inside: false };
    }
    if (dirname(at) === at) return { journal: null, inside };
  }
}

/**
 * Where the redo journal goes inside the working tree's git folder, or null when no git folder lies above the agile folder. Found by reading the file system, never by running git.
 * The name carries the agile folder's place in the working tree, so two agile folders in one tree never share a journal.
 * @param {string} agile @returns {string | null}
 */
export function gitJournalFile(agile) {
  return journalPlace(agile).journal;
}

/** Whether the agile folder is in a git working tree that has no safe place for a journal, because its git folder lies inside the tree and a commit can put files there. @param {string} agile */
export function gitTreeWithoutJournal(agile) {
  const { journal, inside } = journalPlace(agile);
  return journal === null && inside;
}

const TOP_RECORDS = Object.freeze(['backlog.json', 'rules.json', 'project.md', 'REQUIREMENTS.md', 'filed.md', 'declined.md']);

/**
 * Whether a path relative to the agile folder is one a record write may name: a top-level record, a story file, a sprint's record or retro, an epic's record or a release's record, exact in case.
 * A `.` segment and either separator are normalized first; nothing else is accepted, so a journal can name no `.git` path and no file Cadence doesn't keep.
 * @param {unknown} path
 */
export function isRecordPath(path) {
  if (typeof path !== 'string') return false;
  const parts = path.split(/[\\/]/).filter((seg) => seg !== '.');
  if (parts.some((seg) => seg === '')) return false;
  if (parts.length === 1) return TOP_RECORDS.includes(parts[0]);
  if (parts.length === 2) return parts[0] === 'stories' && storyIdOfFile(parts[1]) !== null;
  if (parts.length !== 3) return false;
  const [dir, name, file] = parts;
  if (dir === 'sprints') return sprintNumberOfDir(name) !== null && (file === `sprint${RECORD}` || file === `retro${RECORD}`);
  if (dir === 'epics') return validEpicId(name) && file === `epic${RECORD}`;
  return dir === 'releases' && tagSafeVersion(name) && file === `release${RECORD}`;
}

/** Where each epic's folder goes. @param {string} agile */
export function epicsDir(agile) {
  return join(agile, 'epics');
}

/** An epic's record, inside whichever agile folder is being read or built. @param {string} agile @param {string} epic */
export function epicFile(agile, epic) {
  return join(epicsDir(agile), epic, `epic${RECORD}`);
}

/** Where each sprint's folder goes. @param {string} agile */
export function sprintsDir(agile) {
  return join(agile, 'sprints');
}

/** A sprint's record. @param {string} agile @param {string | number} sprint */
export function sprintFile(agile, sprint) {
  return join(sprintsDir(agile), String(sprint), `sprint${RECORD}`);
}

/** A sprint's landing working file, beside its record. Git ignores it, so no tracked file changes while a landing runs. @param {string} agile @param {string | number} sprint */
export function landingFile(agile, sprint) {
  return join(sprintsDir(agile), String(sprint), `landing${RECORD}`);
}

/** Every sprint's landing file as one glob, spelled the way the repository's exclude file takes it once it is made relative to the repository. @param {string} agile */
export function landingGlob(agile) {
  return join(sprintsDir(agile), '*', `landing${RECORD}`);
}

/** What the last run of a landing's test command printed, beside the landing file, and ignored the way it is. @param {string} agile @param {string | number} sprint */
export function landingOutFile(agile, sprint) {
  return join(sprintsDir(agile), String(sprint), 'landing-suite.log');
}

/** Every sprint's suite output as one glob, spelled as `landingGlob` is. @param {string} agile */
export function landingOutGlob(agile) {
  return join(sprintsDir(agile), '*', 'landing-suite.log');
}

/** A sprint's retrospective, beside its record. @param {string} agile @param {string | number} sprint */
export function sprintRetroFile(agile, sprint) {
  return join(sprintsDir(agile), String(sprint), `retro${RECORD}`);
}

/** The file the agile folder's one lock is taken on; the lock itself is its `.lock` sibling. @param {string} agile */
export function agileLockFile(agile) {
  return join(agile, 'agile');
}

const STORY_RECORDS = '.records';

/** Where a story's review fires leave their records: a folder beside its file, named for it. @param {string} file a story's file */
export function storyRecordsDir(file) {
  return join(dirname(file), `${basename(file)}${STORY_RECORDS}`);
}

const LEFT_BEHIND = '.left-behind';

/**
 * Where a send-back puts a sprint's own held findings, beside its records folder: a name `storyRecordsDirs` doesn't walk, so no queue read lists what is in it.
 * @param {string} file the record the folder sits beside
 */
export function leftBehindDir(file) {
  return join(dirname(file), `${basename(file)}${LEFT_BEHIND}`);
}

/**
 * Every story records folder under the agile folder, and what couldn't be read on the way. Nothing is followed: a link
 * is listed as the folder it stands in for, so its reader refuses it, and a link to a folder is never walked.
 * @param {string} agile @returns {{dirs: string[], failed: {path: string, error: string}[]}}
 */
export function storyRecordsDirs(agile) {
  /** @type {string[]} */
  const dirs = [];
  /** @type {{path: string, error: string}[]} */
  const failed = [];
  const walk = (/** @type {string} */ at) => {
    let ents;
    try { ents = readdirSync(at, { withFileTypes: true }); } catch (e) {
      if (!e || /** @type {any} */ (e).code !== 'ENOENT') failed.push({ path: at, error: e && /** @type {any} */ (e).message ? /** @type {any} */ (e).message : String(e) });
      return;
    }
    for (const ent of ents) {
      const path = join(at, ent.name);
      // the writer builds the lowercase name and accepts any story file, so a case-folding volume or a story inside a
      // records folder must still be found, and anything else at a records name is a fault for the reader to refuse
      if (ent.name.toLowerCase().endsWith(STORY_RECORDS) && !ent.isDirectory() && !ent.isSymbolicLink()) {
        failed.push({ path, error: 'a file where a story records folder should be - not read' });
        continue;
      }
      if (ent.name.toLowerCase().endsWith(STORY_RECORDS)) dirs.push(path);
      if (ent.isDirectory()) walk(path);
    }
  };
  let root = null;
  try { root = lstatSync(agile); } catch { /* no agile folder: no story, no folder */ }
  if (root && !root.isDirectory()) failed.push({ path: agile, error: 'a link or file where the agile folder should be - not followed' });
  else if (root) walk(agile);
  // code-unit order, what bare .sort() gave; localeCompare would reshuffle it by locale
  return { dirs: dirs.sort(byCodeUnit), failed };
}
