// @ts-check
// project-homes.mjs - where a project keeps its tasks, its captures and its two findings ledgers, which the two paths don't share
// the state file's marker says which path, so whatever writes or reads one of them asks here and never spells it
'use strict';

import { lstatSync } from 'node:fs';
import { join, relative, resolve, sep } from 'node:path';
import { insideRoot, within } from './contained.mjs';
import { agileDeclinedFile, agileDir, agileFiledFile, agileTasksDir } from './agile-paths.mjs';
import { declinedPath, ensureRecordsDir, filedPath, makeDir } from './planning-store.mjs';
import { readState } from './project-state.mjs';

/** The tasks folder beside phases/ in an archived project. */
export const TASKS_DIR = 'tasks';

/**
 * Which path a project's marker puts it on: 'agile' is the new path (layout 3), 'needs-converting' is a project Cadence 4.5.1's
 * agile path made (layout 2), and 'old' is every other state, a damaged one included.
 * @param {string} planningRoot @returns {'agile' | 'needs-converting' | 'old'}
 */
export function projectPath(planningRoot) {
  const state = readState(planningRoot);
  if (state.kind !== 'invalid') return 'old';
  if (state.reason === 'agile-path') return 'agile';
  return state.reason === 'agile-needs-converting' ? 'needs-converting' : 'old';
}

/** A refusal's reason for a state file that is there but not valid: either agile marker's own, so each reads apart from damage. @param {string} [why] */
export function invalidReason(why) {
  return why === 'agile-path' || why === 'agile-needs-converting' ? why : 'invalid-state';
}

/** The next step for a state file that is there but not valid, by why it is not. @param {string} why */
export function invalidHint(why) {
  if (why === 'agile-needs-converting') return "the agile path of Cadence 4.5.0 to 4.7.0 made this project, so it needs converting before this Cadence can run it, and /cad-agile offers to convert it; nothing was changed";
  if (why === 'newer-layout') return 'this project was written by a newer Cadence - update the plugin; the file was not touched';
  if (why === 'unreadable') return 'make the state file readable and re-run - it was not touched, since a file that could not be read may still be valid';
  return 'put the state file back from git or your backup, or remove it when the project is planned in phases, since /cad-agile reads those from their own files; nothing was changed';
}

/** @param {string} planningRoot */
export function onAgilePath(planningRoot) {
  return projectPath(planningRoot) === 'agile';
}

/**
 * The refusal a shared seam gives a project Cadence 4.5.1's agile path made, or null for any other. Its ledgers sit under
 * `agile/`, which this Cadence no longer answers for, so a seam that picked a home anyway would write old-path files into it.
 * @param {string} planningRoot @returns {{detail: string, hint: string} | null}
 */
export function convertingRefusal(planningRoot) {
  if (projectPath(planningRoot) !== 'needs-converting') return null;
  return { detail: `${planningRoot} was made by Cadence 4.5.1's agile path`,
    hint: "the agile path of Cadence 4.5.0 to 4.7.0 made this project, so it needs converting before this Cadence can run it, and /cad-agile offers to convert it; nothing was changed" };
}

/**
 * The folder that holds each task's own, and how it reads from the planning root.
 * @param {string} planningRoot @returns {{path: string, rel: string}}
 */
export function tasksHome(planningRoot) {
  const path = onAgilePath(planningRoot) ? agileTasksDir(agileDir(planningRoot)) : join(planningRoot, TASKS_DIR);
  return { path, rel: fromRoot(planningRoot, path) };
}

/** @param {string} planningRoot */
export function filedHome(planningRoot) {
  return onAgilePath(planningRoot) ? agileFiledFile(agileDir(planningRoot)) : filedPath(planningRoot);
}

/** @param {string} planningRoot */
export function declinedHome(planningRoot) {
  return onAgilePath(planningRoot) ? agileDeclinedFile(agileDir(planningRoot)) : declinedPath(planningRoot);
}

/** A path under the planning root with `/` between its parts. @param {string} planningRoot @param {string} path */
export function fromRoot(planningRoot, path) {
  return relative(planningRoot, path).split(sep).join('/');
}

/**
 * Why an agile project has no folder to write into, or null. Nothing but a start may make that folder, so a seam that
 * finds it missing sends the user to `/cad-agile`. An old-path project is always null.
 * @param {string} planningRoot @returns {string | null}
 */
export function missingRelease(planningRoot) {
  if (!onAgilePath(planningRoot)) return null;
  const agile = agileDir(planningRoot);
  let st = null;
  try { st = lstatSync(agile); } catch { /* a start never got that far */ }
  if (st && st.isDirectory()) return null;
  return `${agile} is not a real folder, so the agile folder isn't there - run /cad-agile, which makes it`;
}

/**
 * Make the ledgers' folder, or say why it can't be used.
 * @param {string} planningRoot @returns {{ok: true} | {ok: false, reason: string}}
 */
export function ensureLedgerDir(planningRoot) {
  const converting = convertingRefusal(planningRoot);
  if (converting !== null) return { ok: false, reason: `${converting.detail} - ${converting.hint}` };
  if (onAgilePath(planningRoot)) {
    const missing = missingRelease(planningRoot);
    return missing === null ? { ok: true } : { ok: false, reason: missing };
  }
  makeDir(planningRoot);
  const records = ensureRecordsDir(planningRoot);
  return records.ok ? { ok: true } : { ok: false, reason: `the records folder is not usable (${records.reason})` };
}

/**
 * Whether a named file may stand for a sprint or a story: the project is on the agile path, and the file is a plain file,
 * not a link, inside the agile folder, whose path from the planning root holds no whitespace and no comma. The last is for
 * `workflow-run`'s `--plans`, which splits on commas and reads one token a row, so a path it can't read back is refused at every
 * seam. Every refusal names the one thing that failed, and `rel` is the path every record carries.
 * @param {string} planningRoot @param {string} file @returns {{ok: true, rel: string} | {ok: false, reason: string}}
 */
export function agileFileJudge(planningRoot, file) {
  const no = (/** @type {string} */ reason) => /** @type {{ok: false, reason: string}} */ ({ ok: false, reason });
  if (!onAgilePath(planningRoot)) return no(`${planningRoot} is not on the agile path, so it has no sprint or story to name`);
  const agile = resolve(agileDir(planningRoot));
  const abs = resolve(file);
  if (abs === agile || !within(abs, agile)) return no(`${file} is not inside ${agile}`);
  let st;
  try { st = lstatSync(abs); } catch { return no(`${file} is not a file`); }
  if (st.isSymbolicLink()) return no(`${file} is a link, not a plain file`);
  if (!st.isFile()) return no(`${file} is not a plain file`);
  if (!insideRoot(agile, abs)) return no(`${file} is reached through a link that leaves ${agile}`);
  const rel = fromRoot(planningRoot, abs);
  if (/[\s,]/.test(rel)) return no(`${rel} holds whitespace or a comma, which a --plans list can't carry`);
  return { ok: true, rel };
}

/**
 * The sprint and story flags of one call, judged together: a story needs its sprint, and each file passes `agileFileJudge`.
 * Neither given is fine and carries nothing. The reason names its flag and no command, which the caller puts first.
 * @param {string} planningRoot @param {string | undefined} sprint @param {string | undefined} story
 * @returns {{ok: true, sprint?: string, story?: string} | {ok: false, reason: string}}
 */
export function judgeSprintStory(planningRoot, sprint, story) {
  if (story !== undefined && sprint === undefined) return { ok: false, reason: '--story needs --sprint, the sprint the story belongs to' };
  /** @type {{ok: true, sprint?: string, story?: string}} */
  const out = { ok: true };
  for (const [flag, key, file] of /** @type {const} */ ([['--sprint', 'sprint', sprint], ['--story', 'story', story]])) {
    if (file === undefined) continue;
    const judged = agileFileJudge(planningRoot, file);
    if (judged.ok === false) return { ok: false, reason: `${flag} ${judged.reason}` };
    out[key] = judged.rel;
  }
  return out;
}
