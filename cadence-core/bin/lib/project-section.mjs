// @ts-check
// project-section.mjs - where a project's own settings are saved: its section of the global file, made when it has
// neither a section nor an old .planning/config.json, or the old file while that is still the one being read.
// Writing a section beside a live old file would hide the rest of that file, so the old file stays the home until
// the project is converted. The global file is changed only under its lock and read again inside it, since two
// projects can save at once; a symlinked one is written through to its target, as atomicWrite would replace the link.
'use strict';

import { existsSync, readFileSync } from 'node:fs';
import { dirname, isAbsolute } from 'node:path';
import { GLOBAL_CONFIG, PROJECTS_KEY, isPlainObject, layerIdentity, projectDirOf, projectLayer, projectNames, readLayer } from './config-merge.mjs';
import { atomicWrite, makeDir, withPlanningFileLock } from './planning-store.mjs';

/** @typedef {{reason: string, detail: string, hint: string}} Refusal */

/** @param {string} reason @param {string} detail @param {string} hint @returns {{kind: 'refused'} & Refusal} */
const refused = (reason, detail, hint) => ({ kind: 'refused', reason, detail, hint });

const NO_PATH = refused('invalid', 'a project setting needs a separate, absolute user config path: this machine has none',
  'give CADENCE_GLOBAL_CONFIG an absolute path outside the project, then re-run');

/**
 * Where the project at `repoFile` keeps its settings, read and not written: its `section` (found by repo name, then
 * by folder path), an old `file` while it has no section, or `new` when it has neither, so a save makes the section.
 * A global file that won't parse, or whose `projects` or section isn't an object, can't take a section, so it's
 * `refused` unless the old file is there to answer.
 * @param {string} repoFile the project's `.planning/config.json`, there or not
 * @returns {{kind: 'file'} | {kind: 'section', name: string, layer: any} | {kind: 'new', name: string} | ({kind: 'refused'} & Refusal)}
 */
export function locateProject(repoFile) {
  const dir = projectDirOf(repoFile);
  if (dir === null) return { kind: 'file' };
  const global = readLayer(GLOBAL_CONFIG);
  const found = projectLayer(repoFile, global);
  if (found.kind === 'found') return { kind: 'section', name: found.name, layer: found.section };
  if (existsSync(repoFile)) return { kind: 'file' };
  const hint = `repair ${GLOBAL_CONFIG} so its top level, "${PROJECTS_KEY}" and this project's section are JSON objects, then re-run`;
  if (found.kind === 'torn') return refused('read', found.why, hint);
  if (global.warning !== null) return refused('read', `cannot read/parse ${GLOBAL_CONFIG}: ${global.warning}`, hint);
  if (global.present && !isPlainObject(global.value)) {
    return refused('invalid', `${GLOBAL_CONFIG}: top-level config must be a JSON object`, hint);
  }
  const names = projectNames(dir);
  return { kind: 'new', name: names.repo ?? names.path };
}

/**
 * Change the project's section of the global file. `edit` gets the section as it is now (`{}` for a new one) and
 * returns the section to keep, or null when nothing changed, and then nothing is written. It may mutate what it
 * gets, and may throw: the lock is let go either way.
 * The section goes under the project's repo name whenever it has one, and a section found by folder path moves
 * there, since setup saves answers before the repository has a remote.
 * `where: 'file'` means the settings are still in the old project file, and nothing was written.
 * @param {string} repoFile the project's `.planning/config.json`
 * @param {(layer: any) => any} edit
 * @returns {{ok: true, where: 'file'} | {ok: true, where: 'section', file: string, name: string, from: string|null, wrote: boolean} | ({ok: false} & Refusal)}
 */
export function saveProjectSettings(repoFile, edit) {
  const dir = projectDirOf(repoFile);
  if (dir === null) return { ok: true, where: 'file' };
  const first = locateProject(repoFile);
  if (first.kind === 'file') return { ok: true, where: 'file' };
  if (first.kind === 'refused') return { ok: false, reason: first.reason, detail: first.detail, hint: first.hint };
  // a project with no section yet is given one only for a change, so a call that changes nothing touches nothing
  if (first.kind === 'new' && (edit({}) ?? null) === null) return { ok: true, where: 'section', file: GLOBAL_CONFIG, name: first.name, from: null, wrote: false };
  const target = isAbsolute(GLOBAL_CONFIG) ? layerIdentity(GLOBAL_CONFIG) : null;
  if (target === null) return { ok: false, reason: NO_PATH.reason, detail: NO_PATH.detail, hint: NO_PATH.hint };
  makeDir(dirname(target));
  const locked = withPlanningFileLock(target, () => {
    // read again inside the lock: what was seen above may be a save that has since landed
    /** @type {any} */
    let top = {};
    if (existsSync(target)) {
      try { top = JSON.parse(readFileSync(target, 'utf8')); } catch (e) {
        return refused('read', `cannot read/parse ${GLOBAL_CONFIG}: ${/** @type {Error} */ (e).message}`,
          'repair the JSON in the file the detail names and re-run - a save will not overwrite a file it could not read');
      }
    }
    if (!isPlainObject(top)) return refused('invalid', `${GLOBAL_CONFIG}: top-level config must be a JSON object`, 'make the top level of that file a JSON object, then re-run');
    const sections = Object.hasOwn(top, PROJECTS_KEY) ? top[PROJECTS_KEY] : {};
    if (!isPlainObject(sections)) return refused('invalid', `${GLOBAL_CONFIG}: "${PROJECTS_KEY}" must be a JSON object of project sections`, 'make it a JSON object, then re-run');
    const names = projectNames(dir);
    const home = names.repo ?? names.path;
    const existing = [names.repo, names.path].find((n) => n !== null && Object.hasOwn(sections, n));
    if (existing === undefined && existsSync(repoFile)) return /** @type {const} */ ({ kind: 'file' });
    const layer = existing === undefined ? {} : sections[existing];
    if (!isPlainObject(layer)) return refused('invalid', `${GLOBAL_CONFIG}: the section for project "${existing}" must be a JSON object`, 'make it a JSON object, then re-run');
    const next = edit(layer);
    const from = existing !== undefined && existing !== home ? existing : null;
    if (next === null || next === undefined) return { kind: 'section', file: GLOBAL_CONFIG, name: existing ?? home, from: null, wrote: false };
    // defined, not assigned, as everywhere a name from outside lands in an object
    const kept = { ...sections };
    if (from !== null) delete kept[from];
    Object.defineProperty(kept, home, { value: next, writable: true, enumerable: true, configurable: true });
    const whole = { ...top };
    Object.defineProperty(whole, PROJECTS_KEY, { value: kept, writable: true, enumerable: true, configurable: true });
    atomicWrite(target, JSON.stringify(whole, null, 2) + '\n');
    return { kind: 'section', file: GLOBAL_CONFIG, name: home, from, wrote: true };
  }, 'locked');
  if (locked.ok === false) return { ok: false, reason: locked.reason, detail: locked.detail, hint: 'another save holds the lock on the user config; re-run in a moment' };
  /** @type {any} */
  const got = locked.value;
  if (got.kind === 'refused') return { ok: false, reason: got.reason, detail: got.detail, hint: got.hint };
  if (got.kind === 'file') return { ok: true, where: 'file' };
  return { ok: true, where: 'section', file: got.file, name: got.name, from: got.from, wrote: got.wrote };
}
