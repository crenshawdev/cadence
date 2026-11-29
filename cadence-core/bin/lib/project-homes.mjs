// @ts-check
// project-homes.mjs - where a project keeps its tasks, its captures and its two findings ledgers, which the two paths don't share
// the state file's marker says which path, so whatever writes or reads one of them asks here and never spells it
'use strict';

import { lstatSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { agileBacklogFile, agileDeclinedFile, agileDir, agileFiledFile, agileTasksDir } from './agile-paths.mjs';
import { declinedPath, ensureRecordsDir, filedPath, makeDir } from './planning-store.mjs';
import { readState } from './project-state.mjs';

/** The old path's tasks folder: beside `phases/`, not in it, or the next milestone close archives it as a phase. */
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
    hint: "Cadence 4.5.1's agile path made this project, so it needs converting before this Cadence can run it; nothing was changed" };
}

/**
 * The folder that holds each task's own, and how it reads from the planning root.
 * @param {string} planningRoot @returns {{path: string, rel: string}}
 */
export function tasksHome(planningRoot) {
  const path = onAgilePath(planningRoot) ? agileTasksDir(agileDir(planningRoot)) : join(planningRoot, TASKS_DIR);
  return { path, rel: fromRoot(planningRoot, path) };
}

/** The file a capture is added to. @param {string} planningRoot */
export function captureHome(planningRoot) {
  return onAgilePath(planningRoot) ? agileBacklogFile(agileDir(planningRoot)) : join(planningRoot, 'CAPTURE.md');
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
 * Why an agile project has no folder to write into, or null. Nothing but a start may make that folder: one made here
 * would read as a release and the next start would refuse. An old-path project is always null.
 * @param {string} planningRoot @returns {string | null}
 */
export function missingRelease(planningRoot) {
  if (!onAgilePath(planningRoot)) return null;
  const agile = agileDir(planningRoot);
  let st = null;
  try { st = lstatSync(agile); } catch { /* a start never got that far */ }
  if (st && st.isDirectory()) return null;
  return `${agile} is not a real folder, so this project has no release - run /cad-agile, which says how to finish its start`;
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
