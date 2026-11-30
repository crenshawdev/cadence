// @ts-check
// agile-paths.mjs - the one place that spells where the agile path keeps its files, so a planning store can move them later
// pure: a planning root in, a path out, except storyRecordsDirs, which lists folders
'use strict';

import { lstatSync, readdirSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';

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

/** The agile path's backlog of open todos, seeds and notes. @param {string} agile */
export function agileBacklogFile(agile) {
  return join(agile, 'backlog.md');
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

/** What the project is, its constraints and its standing rules, inside whichever agile folder is being read or built. @param {string} agile */
export function projectFile(agile) {
  return join(agile, 'project.md');
}

/** The release's own file, inside whichever agile folder is being read or built. @param {string} agile */
export function releaseFile(agile) {
  return join(agile, 'release.md');
}

/** An epic's file, inside whichever agile folder is being read or built. @param {string} agile @param {string} epic */
export function epicFile(agile, epic) {
  return join(agile, 'epics', epic, 'epic.md');
}

/** Where each closed release's files go, a folder per version. @param {string} agile */
export function releasesDir(agile) {
  return join(agile, 'releases');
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

/** An epic's retrospective, written as it's accepted. @param {string} agile @param {string} epic */
export function retroFile(agile, epic) {
  return join(agile, 'epics', epic, 'retro.md');
}

/** A story's file, beside its epic's. @param {string} agile @param {string} story */
export function storyFile(agile, story) {
  return join(agile, 'epics', story.replace(/-\d+$/, ''), `${story}.md`);
}

/** The number a story file's name carries in that epic, or null when the name isn't one. @param {string} name @param {string} epic */
export function storyNumber(name, epic) {
  const m = /^(E-\d{2,})-([1-9]\d*)\.md$/.exec(name);
  return m && m[1] === epic ? Number(m[2]) : null;
}

const STORY_RECORDS = '.records';

/** Where a story's review fires leave their records: a folder beside its file, named for it. @param {string} file a story's file */
export function storyRecordsDir(file) {
  return join(dirname(file), `${basename(file)}${STORY_RECORDS}`);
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
  return { dirs: dirs.sort((a, b) => (a < b ? -1 : a > b ? 1 : 0)), failed };
}
