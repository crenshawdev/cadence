// @ts-check
// project-state.mjs - the one reader and writer of `.planning/records/state.json`, where a project's phase, plan and
// requirement status, its cursor and whether a cycle is open live
// node: builtins plus the write module, on purpose: route.mjs and the log writers read the stamp through this file
// the stamp is `layout`, a number of this file's own, never the plugin version and never `UAT_FIELDS_VERSION`
// `version` and `generation` are the two keys the Rust-era `.planning/state.json` opens with, so neither is used here,
// and nothing in this file opens that path: a file at that name is a leftover, never state and never a stamp
// a read answers with a value and never throws; a write validates, takes the lock and replaces the file atomically
'use strict';

import { existsSync, lstatSync, readFileSync } from 'node:fs';
import { atomicWrite, durableWrite, ensureRecordsDir, recordsDir, statePath, withPlanningFileLock } from './planning-store.mjs';

export { statePath };

/** The layout this code writes and reads. Bump it when the file's shape changes. */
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

// the six lifecycle words a cursor may carry; planning-files.mjs owns the list and this file can't import it, so a test pins them equal
export const CURSOR_WORDS = Object.freeze([
  'ready to plan', 'context gathered', 'planned', 'executed', 'phase complete', 'paused',
]);

/** The four words `status` gives a phase. */
export const PHASE_STATUSES = Object.freeze(['unplanned', 'planned', 'executed', 'complete']);

/**
 * @typedef {{phase: number, status: string, next: string, updated: string, plan?: {k: number, j: number, name?: string}}} StateCursor
 * @typedef {{n: number, name: string, description: string, status: string, plans: {file: string, finished: boolean}[]}} StatePhase
 * @typedef {{id: string, phase: number | null, status: string}} StateRequirement
 * @typedef {{cycleOpen: boolean, cursor: StateCursor | null, phases: StatePhase[], requirements: StateRequirement[]}} ProjectState
 */

const isObj = (/** @type {unknown} */ v) => typeof v === 'object' && v !== null && !Array.isArray(v);
const isNum = (/** @type {unknown} */ v) => typeof v === 'number' && Number.isFinite(v) && v >= 0;
const isLine = (/** @type {unknown} */ v) => typeof v === 'string' && !/[\r\n]/.test(v);
const isWord = (/** @type {unknown} */ v) => isLine(v) && /** @type {string} */ (v).trim() !== '';

/**
 * Check a state's shape and rebuild it in the file's key order, or say which field is wrong.
 * Rebuilding is what makes a rewrite of an unchanged state byte-identical, and drops anything this layout doesn't name.
 * @param {unknown} raw
 * @returns {{ok: true, state: ProjectState} | {ok: false, detail: string}}
 */
function shapeOf(raw) {
  const bad = (/** @type {string} */ what) => ({ ok: /** @type {const} */ (false), detail: what });
  if (!isObj(raw)) return bad('the state is not an object');
  const s = /** @type {Record<string, any>} */ (raw);
  if (typeof s.cycleOpen !== 'boolean') return bad('cycleOpen is not true or false');

  /** @type {StateCursor | null} */
  let cursor = null;
  if (s.cursor !== null) {
    const c = s.cursor;
    if (!isObj(c)) return bad('cursor is neither an object nor null');
    if (!isNum(c.phase)) return bad('cursor.phase is not a phase number');
    if (!CURSOR_WORDS.includes(c.status)) return bad('cursor.status is not one of the six lifecycle words');
    if (!isWord(c.next)) return bad('cursor.next is not one non-empty line');
    if (typeof c.updated !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(c.updated)) {
      return bad('cursor.updated is not a YYYY-MM-DD date');
    }
    cursor = { phase: c.phase, status: c.status, next: c.next, updated: c.updated };
    if (c.plan !== undefined) {
      const p = c.plan;
      if (!isObj(p) || !Number.isInteger(p.k) || !Number.isInteger(p.j) || p.k < 1 || p.j < 1
        || (p.name !== undefined && !isWord(p.name))) {
        return bad('cursor.plan is not {k, j, name?}');
      }
      cursor.plan = { k: p.k, j: p.j, ...(p.name !== undefined ? { name: p.name } : {}) };
    }
  }

  if (!Array.isArray(s.phases)) return bad('phases is not a list');
  /** @type {StatePhase[]} */
  const phases = [];
  for (const [i, p] of s.phases.entries()) {
    const at = `phases[${i}]`;
    if (!isObj(p)) return bad(`${at} is not an object`);
    if (!isNum(p.n)) return bad(`${at}.n is not a phase number`);
    if (!isWord(p.name)) return bad(`${at}.name is not one non-empty line`);
    if (!isLine(p.description)) return bad(`${at}.description is not one line`);
    if (!PHASE_STATUSES.includes(p.status)) return bad(`${at}.status is not one of ${PHASE_STATUSES.join(', ')}`);
    if (!Array.isArray(p.plans)) return bad(`${at}.plans is not a list`);
    const plans = [];
    for (const [j, pl] of p.plans.entries()) {
      if (!isObj(pl) || !isWord(pl.file) || /[/\\]/.test(pl.file) || typeof pl.finished !== 'boolean') {
        return bad(`${at}.plans[${j}] is not {file, finished}`);
      }
      plans.push({ file: pl.file, finished: pl.finished });
    }
    phases.push({ n: p.n, name: p.name, description: p.description, status: p.status, plans });
  }

  if (!Array.isArray(s.requirements)) return bad('requirements is not a list');
  /** @type {StateRequirement[]} */
  const requirements = [];
  for (const [i, r] of s.requirements.entries()) {
    const at = `requirements[${i}]`;
    if (!isObj(r)) return bad(`${at} is not an object`);
    if (!isWord(r.id)) return bad(`${at}.id is not one non-empty line`);
    if (r.phase !== null && !isNum(r.phase)) return bad(`${at}.phase is neither a phase number nor null`);
    if (!isLine(r.status)) return bad(`${at}.status is not one line`);
    requirements.push({ id: r.id, phase: r.phase, status: r.status });
  }
  return { ok: true, state: { cycleOpen: s.cycleOpen, cursor, phases, requirements } };
}

/**
 * The file's bytes for a state already through `shapeOf`: stable key order, two-space indent, trailing newline.
 * @param {ProjectState} state
 */
function serialize(state) {
  return `${JSON.stringify({ [STAMP_KEY]: STATE_LAYOUT, ...state }, null, 2)}\n`;
}

/**
 * @typedef {{kind: 'absent'} | {kind: 'valid', state: ProjectState}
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
  const shaped = shapeOf(raw);
  if (shaped.ok === false) return { kind: 'invalid', reason: 'bad-shape', detail: shaped.detail };
  return { kind: 'valid', state: shaped.state };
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
 *   | 'cycle-open' | 'records-unwritable' | 'state-locked' | 'write-failed'
 *   | 'state-absent' | 'old-path' | 'not-json' | 'no-stamp' | 'unreadable', detail: string}} StateWrite
 */

/**
 * Write the state to disk while the lock is held. An unchanged state writes nothing, so a second identical write
 * leaves the same bytes and the same mtime. A newer layout, either agile marker or a project that needs converting on disk is never replaced; any other
 * invalid file is, since that is how a damaged one is rebuilt.
 * @param {string} file @param {ProjectState} state
 * @returns {StateWrite}
 */
function commit(file, state) {
  const next = serialize(state);
  let prior = null;
  try { prior = readFileSync(file, 'utf8'); } catch { /* absent, the first write */ }
  if (prior !== null) {
    const was = judge(prior);
    if (was.kind === 'invalid' && (was.reason === 'newer-layout' || was.reason === 'agile-path' || was.reason === 'agile-needs-converting')) {
      return { ok: false, reason: was.reason, detail: was.detail };
    }
    if (prior === next) return { ok: true, changed: false };
  }
  atomicWrite(file, next);
  return { ok: true, changed: true };
}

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
 * Validate and write a whole state under the lock.
 * @param {string} planningRoot @param {ProjectState} state
 * @returns {StateWrite}
 */
export function writeState(planningRoot, state) {
  const shaped = shapeOf(state);
  if (shaped.ok === false) return { ok: false, reason: 'bad-shape', detail: shaped.detail };
  return locked(planningRoot, (file) => commit(file, shaped.state));
}

/**
 * Does a state hold nothing at all? A seam call in a folder with no project stamps one, so it says nothing about the old path.
 * @param {ProjectState} s
 */
export function emptyState(s) {
  return !s.cycleOpen && s.cursor === null && s.phases.length === 0 && s.requirements.length === 0;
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
    // the switch judged it landed under a lock old-path writers don't take, so a cycle they opened since shows here first
    if (switching && was.state.cycleOpen) return { ok: false, reason: 'cycle-open', detail: `${file} holds a cycle opened since the switch judged it landed` };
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

/** The invalid states a rebuild may replace: ones it read and judged. A newer layout, an agile marker or a file it could not read is not one. */
export const REBUILDABLE = ['not-json', 'no-stamp', 'bad-shape'];

/**
 * Replace a state file that is there and does not parse with `state`, the look and the write under one lock, so a state
 * another call made valid meanwhile is never overwritten. A valid or absent file is left alone (`changed: false`), since a
 * valid one may hold what no artifact does. `afterWrite` renders the views under the same lock, as in `updateState`.
 * @param {string} planningRoot @param {ProjectState} state @param {(state: ProjectState) => void} [afterWrite]
 * @returns {(StateWrite & {ok: true, was: StateRead['kind'] | string}) | (Exclude<StateWrite, {ok: true}> & {stateWritten?: boolean})
 *   | {ok: false, reason: 'newer-layout' | 'agile-path' | 'agile-needs-converting' | 'unreadable', detail: string}}
 */
export function rebuildState(planningRoot, state, afterWrite) {
  const shaped = shapeOf(state);
  if (shaped.ok === false) return { ok: false, reason: 'bad-shape', detail: shaped.detail };
  const box = /** @type {{was: string, refused: {reason: 'newer-layout' | 'agile-path' | 'agile-needs-converting' | 'unreadable', detail: string} | null, committed: boolean}} */ ({ was: 'absent', refused: null, committed: false });
  const wrote = locked(planningRoot, (file) => {
    const now = readState(planningRoot);
    box.was = now.kind === 'invalid' ? now.reason : now.kind;
    if (now.kind !== 'invalid') return { ok: true, changed: false };
    if (!REBUILDABLE.includes(now.reason)) {
      box.refused = { reason: /** @type {'newer-layout' | 'agile-path' | 'agile-needs-converting' | 'unreadable'} */ (now.reason), detail: `${file}: ${now.detail}` };
      return { ok: true, changed: false };
    }
    const done = commit(file, shaped.state);
    if (done.ok) box.committed = true;
    if (done.ok && afterWrite) afterWrite(structuredClone(shaped.state));
    return done;
  });
  if (box.refused) return { ok: false, ...box.refused };
  if (wrote.ok) return { ...wrote, was: box.was };
  const failed = /** @type {Exclude<StateWrite, {ok: true}>} */ (wrote);
  return box.committed ? { ...failed, stateWritten: true } : failed;
}

/**
 * Read, change and write with the lock held across all three, so two seams updating different facts can't erase each
 * other. `change` gets a copy and returns the next state. A file that is absent or invalid is a refusal, not a
 * rebuild: this is for a project that already has a state.
 * `afterWrite` runs under the same lock once the state is on disk, with the state as written: the seams render the
 * generated files there, so two writers can't leave a view that shows the older of two states. A throw from it comes
 * back as `write-failed` with `stateWritten: true`, since the state itself is already down by then.
 * @param {string} planningRoot @param {(state: ProjectState) => ProjectState} change
 * @param {(state: ProjectState) => void} [afterWrite]
 * @returns {(StateWrite & {ok: true, state: ProjectState}) | (Exclude<StateWrite, {ok: true}> & {stateWritten?: boolean}) | {ok: false, reason: 'state-absent' | 'state-invalid', why?: string, detail: string}}
 */
export function updateState(planningRoot, change, afterWrite) {
  // an unlocked look first, so a project with no state gets its refusal without a records folder appearing
  if (readState(planningRoot).kind === 'absent') return { ok: false, reason: 'state-absent', detail: 'there is no state file to update' };
  // one holder, so the body's assignments aren't narrowed away from the code after it
  const box = /** @type {{result: ProjectState | null, committed: boolean, refused: {reason: 'state-absent' | 'state-invalid', why?: string, detail: string} | null}} */ ({ result: null, committed: false, refused: null });
  const wrote = locked(planningRoot, (file) => {
    const now = readState(planningRoot);
    if (now.kind === 'absent') { box.refused = { reason: 'state-absent', detail: 'there is no state file to update' }; return { ok: true, changed: false }; }
    if (now.kind === 'invalid') { box.refused = { reason: 'state-invalid', why: now.reason, detail: `${file}: ${now.reason} - ${now.detail}` }; return { ok: true, changed: false }; }
    const next = shapeOf(change(structuredClone(now.state)));
    if (next.ok === false) return { ok: false, reason: 'bad-shape', detail: next.detail };
    box.result = next.state;
    const done = commit(file, next.state);
    if (done.ok) box.committed = true;
    if (done.ok && afterWrite) afterWrite(structuredClone(next.state));
    return done;
  });
  if (box.refused) return { ok: false, ...box.refused };
  if (wrote.ok && box.result) return { ...wrote, state: box.result };
  return box.committed ? { .../** @type {Exclude<StateWrite, {ok: true}>} */ (wrote), stateWritten: true } : /** @type {Exclude<StateWrite, {ok: true}>} */ (wrote);
}
