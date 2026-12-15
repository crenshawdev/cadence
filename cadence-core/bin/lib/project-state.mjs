// @ts-check
// project-state.mjs - the one reader and writer of `.planning/records/state.json`, which says what kind of project this is:
// the agile marker, an empty stamp, or a state the phase path left, which only /cad-agile's move looks at
// node: builtins plus the write module, on purpose: route.mjs and the log writers read the stamp through this file
// the stamp is `layout`, a number of this file's own, never the plugin version
// a read answers with a value and never throws; a write takes the lock and replaces the file atomically
'use strict';

import { existsSync, lstatSync, readFileSync } from 'node:fs';
import { atomicWrite, durableWrite, ensureRecordsDir, recordsDir, statePath, withPlanningFileLock } from './planning-store.mjs';

export { statePath };

/** The phase path's layout, and the empty stamp's. */
export const STATE_LAYOUT = 1;

/**
 * The layout the agile path's marker carries. Only `markAgile` writes it. It sits above Cadence 4.5.1's own agile layout of 2,
 * so 4.5.1 and older refuse it as newer, and a future `STATE_LAYOUT` bump skips both 2 and 3.
 */
export const AGILE_LAYOUT = 3;

/** Cadence 4.5.1's agile marker: layout 2 with `path: 'agile'`. This Cadence refuses it as a project that needs converting. */
const LEGACY_AGILE_LAYOUT = 2;

/** What the marker names, so a newer old-path layout that reuses the number can't read as the marker. */
const AGILE_PATH = 'agile';

/** The key the stamp sits under. Not `version`, not `generation`. */
export const STAMP_KEY = 'layout';

const isObj = (/** @type {unknown} */ v) => typeof v === 'object' && v !== null && !Array.isArray(v);
/**
 * @typedef {{kind: 'absent'} | {kind: 'valid', state: Record<string, any>}
 *   | {kind: 'invalid', reason: 'not-json' | 'no-stamp' | 'newer-layout' | 'agile-path' | 'agile-needs-converting' | 'bad-shape' | 'unreadable', detail: string}} StateRead
 */

/**
 * Judge a file's text. Order matters: the stamp is looked for before the shape, so a Rust-era file reads as
 * `no-stamp` and not as a field that is wrong.
 * @param {string} text
 * @returns {StateRead}
 */
function judge(text) {
  let raw;
  try { raw = JSON.parse(text); } catch (e) {
    return { kind: 'invalid', reason: 'not-json', detail: `it does not parse as JSON: ${e instanceof Error ? e.message : String(e)}` };
  }
  if (!isObj(raw) || !(STAMP_KEY in raw)) {
    return { kind: 'invalid', reason: 'no-stamp', detail: `it carries no \`${STAMP_KEY}\` number` };
  }
  const layout = raw[STAMP_KEY];
  if (!Number.isInteger(layout) || layout < 1) {
    return { kind: 'invalid', reason: 'bad-shape', detail: `\`${STAMP_KEY}\` is not a positive whole number` };
  }
  if (layout === AGILE_LAYOUT && raw.path === AGILE_PATH) {
    return { kind: 'invalid', reason: 'agile-path', detail: 'this project is on the agile path' };
  }
  if (layout === LEGACY_AGILE_LAYOUT && raw.path === AGILE_PATH) {
    return { kind: 'invalid', reason: 'agile-needs-converting',
      detail: "the agile path of Cadence 4.5.0 to 4.7.0 made this project and it needs converting" };
  }
  if (layout > STATE_LAYOUT) {
    return { kind: 'invalid', reason: 'newer-layout',
      detail: `it is layout ${layout} and this Cadence reads up to layout ${STATE_LAYOUT} - update Cadence` };
  }
  return { kind: 'valid', state: raw };
}

/**
 * The state file, as a value: absent, a valid state, or invalid with the reason.
 * @param {string} planningRoot
 * @returns {StateRead}
 */
export function readState(planningRoot) {
  let text;
  try { text = readFileSync(statePath(planningRoot), 'utf8'); } catch (e) {
    const code = e && /** @type {any} */ (e).code;
    // no records folder at all (or a file where it belongs) is the same answer as no file: nothing was ever stamped here
    if (code === 'ENOENT' || code === 'ENOTDIR') return { kind: 'absent' };
    return { kind: 'invalid', reason: 'unreadable', detail: `it could not be read: ${code || String(e)}` };
  }
  return judge(text);
}

/**
 * May a log writer append under `records/`? Only in a project stamped with a valid state or marked as on the agile path,
 * since the logs are both paths' own, and never through a link.
 * It creates nothing: hooks and route.mjs call the log writers, and neither may convert a project (D-10). A folder
 * that is a link or not a folder keeps the reason it always had, ahead of the state's.
 * @param {string} planningRoot
 * @returns {{ok: true} | {ok: false, reason: string}}
 */
export function recordsReady(planningRoot) {
  let st;
  try { st = lstatSync(recordsDir(planningRoot)); } catch (e) {
    const code = e && /** @type {any} */ (e).code;
    if (code !== 'ENOENT') return { ok: false, reason: code || 'stat-failed' };
    // no planning root at all stays ENOENT, the token a treeless /cad-task run reads as done; a root with no records was never stamped
    return { ok: false, reason: existsSync(planningRoot) ? 'no-valid-state' : 'ENOENT' };
  }
  if (st.isSymbolicLink()) return { ok: false, reason: 'symlinked-records' };
  if (!st.isDirectory()) return { ok: false, reason: 'ENOTDIR' };
  const got = readState(planningRoot);
  if (got.kind === 'valid' || (got.kind === 'invalid' && got.reason === 'agile-path')) return { ok: true };
  return { ok: false, reason: 'no-valid-state' };
}

/**
 * @typedef {{ok: true, changed: boolean} | {ok: false, reason: 'bad-shape' | 'newer-layout' | 'agile-path' | 'agile-needs-converting' | 'state-present'
 *   | 'records-unwritable' | 'state-locked' | 'write-failed'
 *   | 'state-absent' | 'old-path' | 'not-json' | 'no-stamp' | 'unreadable', detail: string}} StateWrite
 */

/**
 * Run a body holding the state file's lock, turning a refused lock and a throwing write into values.
 * @param {string} planningRoot @param {(file: string) => StateWrite} body
 * @returns {StateWrite}
 */
function locked(planningRoot, body) {
  const made = ensureRecordsDir(planningRoot);
  if (made.ok === false) return { ok: false, reason: 'records-unwritable', detail: `the records folder cannot be used: ${made.reason}` };
  const file = statePath(planningRoot);
  try {
    const run = withPlanningFileLock(file, () => body(file), 'state-locked');
    return run.ok === false ? { ok: false, reason: 'state-locked', detail: run.detail } : run.value;
  } catch (e) {
    return { ok: false, reason: 'write-failed', detail: e instanceof Error ? e.message : String(e) };
  }
}

/**
 * Give a folder with no project in it the empty stamp the run record needs before it appends. A file already there is left alone.
 * @param {string} planningRoot
 * @returns {StateWrite}
 */
export function stampEmpty(planningRoot) {
  return locked(planningRoot, (file) => {
    if (existsSync(file)) return { ok: true, changed: false };
    atomicWrite(file, `${JSON.stringify({ [STAMP_KEY]: STATE_LAYOUT, cycleOpen: false, cursor: null, phases: [], requirements: [] }, null, 2)}\n`);
    return { ok: true, changed: true };
  });
}

/**
 * Does a state hold nothing at all? A seam call in a folder with no project stamps one, so it says nothing about the phase path.
 * @param {Record<string, any>} s
 */
export function emptyState(s) {
  return !s.cycleOpen && !s.cursor && !s.phases?.length && !s.requirements?.length;
}

/**
 * Mark a project as on the agile path, which every old-path command then refuses. A marked project is left as it is, and
 * a project with a state that holds anything is refused untouched, since only a switch may replace an old-path state. A
 * switch passes `copyTo`: the old state is written there from the bytes this lock read, synced, and only then replaced.
 * @param {string} planningRoot @param {string} [copyTo] where a switch keeps the old state
 * @returns {StateWrite}
 */
export function markAgile(planningRoot, copyTo) {
  return locked(planningRoot, (file) => {
    const was = readState(planningRoot);
    // marked already, so whatever copy a first start left is the old state's and nothing here touches it
    if (was.kind === 'invalid' && was.reason === 'agile-path') return { ok: true, changed: false };
    const switching = copyTo !== undefined && was.kind === 'valid';
    if (!switching && (was.kind === 'invalid' || (was.kind === 'valid' && !emptyState(was.state)))) return { ok: false, reason: 'state-present', detail: `${file} is already there` };
    // under the lock every old-path writer takes, so the copy is the state the marker replaces, byte for byte
    if (switching) durableWrite(copyTo, readFileSync(file));
    atomicWrite(file, AGILE_MARKER);
    return { ok: true, changed: true };
  });
}

/**
 * The conversion's one write to the state file: the layout-2 agile marker becomes the layout-3 one, the bytes markAgile writes for a new project.
 * A marker that is already layout 3 is left as it is. Anything else, an absent file included, is refused untouched: no project but a 4.5.x agile one converts.
 * @param {string} planningRoot
 * @returns {StateWrite}
 */
export function convertAgile(planningRoot) {
  // an absent file is refused before the lock, which would make the records folder
  if (readState(planningRoot).kind === 'absent') return { ok: false, reason: 'state-absent', detail: 'there is no state file, so no 4.5.x agile project to convert' };
  return locked(planningRoot, (file) => {
    const was = readState(planningRoot);
    if (was.kind === 'invalid' && was.reason === 'agile-path') return { ok: true, changed: false };
    if (was.kind === 'invalid' && was.reason === 'agile-needs-converting') {
      atomicWrite(file, AGILE_MARKER);
      return { ok: true, changed: true };
    }
    if (was.kind === 'absent') return { ok: false, reason: 'state-absent', detail: 'there is no state file, so no 4.5.x agile project to convert' };
    if (was.kind === 'valid') return { ok: false, reason: 'old-path', detail: `${file} holds an old-path state, which a switch takes and a conversion never does` };
    return { ok: false, reason: was.reason, detail: `${file}: ${was.detail}` };
  });
}

/** The agile marker's bytes, which a new project and a converted one both hold. */
const AGILE_MARKER = `${JSON.stringify({ [STAMP_KEY]: AGILE_LAYOUT, path: AGILE_PATH }, null, 2)}\n`;

/** The invalid states that are damage: ones it read and judged. A newer layout, an agile marker or a file it could not read is not one. */
export const REBUILDABLE = ['not-json', 'no-stamp', 'bad-shape'];
