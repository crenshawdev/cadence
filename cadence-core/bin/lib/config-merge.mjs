// @ts-check
// the one implementation of config layering, repo > global > defaults, so route.mjs and config.mjs can't drift
'use strict';

import { spawnSync } from 'node:child_process';
import { readFileSync, realpathSync } from 'node:fs';
import { homedir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { basename, dirname, isAbsolute, join, relative, resolve as resolvePath, sep } from 'node:path';
import { GLOBAL_ONLY_KEYS, dottedKeyPaths, dottedKeyWarning, stripGlobalOnly, withoutDottedKeys } from './global-only-keys.mjs';
import { classifyOrigin } from './issue-decision.mjs';
import { localGitEnv } from './publish-authorization.mjs';
import { schemaPath } from './test-seam.mjs';
import { isPlainObject } from './text-util.mjs';
export { isPlainObject };

// CADENCE_GLOBAL_CONFIG is a documented relocation, honoured in production and not gated behind CADENCE_TEST_SEAM
// otherwise ~/.claude/cadence/config.json; homedir throws with no passwd entry and no HOME (docker run -u 12345)
// this runs at module load, so '' means "no global layer" and reads as an absent file
function defaultGlobalConfig() {
  try { return join(homedir(), '.claude', 'cadence', 'config.json'); }
  catch { return ''; }
}
export const GLOBAL_CONFIG = process.env.CADENCE_GLOBAL_CONFIG || defaultGlobalConfig();

/**
 * Parse a JSON file, telling an absent layer (silent) from one that fails to parse (a `warning`). Never fatal:
 * `value` is null either way. `present` is true once the file parsed, even to `null` or `0`, so "not an object"
 * warns on presence.
 * @param {string} file
 * @returns {{value: any, warning: string|null, present: boolean}}
 */
export function readLayer(file) {
  try {
    return { value: JSON.parse(readFileSync(file, 'utf8')), warning: null, present: true };
  } catch (e) {
    if (e && e.code === 'ENOENT') return { value: null, warning: null, present: false };
    return { value: null, warning: `config layer ${file} failed to parse and was skipped: ${e.message}`, present: false };
  }
}

/**
 * Deep-merge `over` onto `base`: nested objects recurse, arrays and scalars replace wholesale.
 *
 * It defines each property instead of assigning `merged[k]`, and that's load-bearing: assigning to `__proto__` runs the
 * setter and reparents `merged`, so a repo layer from a clone could plant a prototype that every config read inherits.
 * Defined, it's an inert own key. The result keeps a normal `Object.prototype`, which every caller and
 * deepEqual expects.
 * @param {any} base @param {any} over
 */
export function deepMerge(base, over) {
  if (over === undefined) return base;
  if (base === null || typeof base !== 'object' || Array.isArray(base) ||
      over === null || typeof over !== 'object' || Array.isArray(over)) return over;
  const merged = { ...base };
  for (const [k, v] of Object.entries(over)) {
    Object.defineProperty(merged, k, {
      value: deepMerge(base[k], v), writable: true, enumerable: true, configurable: true,
    });
  }
  return merged;
}

/**
 * Filesystem identity of a layer path: the realpath, else the realpath'd parent plus the basename, else a plain
 * resolve. It sees through symlinks, relative spellings and `..`, which comparing strings can't.
 *
 * Exported so config.mjs's write face asks the same "one file wearing both layer names" question; a second copy
 * would disagree. Never matches a non-string or empty path: GLOBAL_CONFIG is '' where homedir throws, and ''
 * must not match a real target.
 * @param {any} p
 * @returns {string|null}
 */
export function layerIdentity(p) {
  if (typeof p !== 'string' || p === '') return null;
  try { return realpathSync(p); } catch { /* absent - fall through */ }
  try { return join(realpathSync(dirname(p)), basename(p)); } catch { /* dir absent too */ }
  try { return resolvePath(p); } catch { return null; }
}

/**
 * `overruled` is a section's yes that a leftover old project file's no keeps off in this checkout. `unchecked` is the
 * same yes, with the top saying yes too, beside a leftover file that is there but can't be read or parsed: its answer
 * can't be known, so the setting stays off.
 * @typedef {'set' | 'unset' | 'unreadable' | 'overruled' | 'unchecked'} LayerState
 */

// --- a project's section of the global file ------------------------------------------------------------------
// The global file's top level is every project's settings; `projects` holds one section per project, keyed by the
// name projectNames gives it. A project's own settings are in one place at a time: its section when it has one, and
// its old .planning/config.json while that is all it has. Nothing merges the two.

/** The global file's key that holds the sections. */
export const PROJECTS_KEY = 'projects';

/** Where a project's testing policy lives, under its root: the one home of every `testing.*` value, which CI reads too. */
export const POLICY_PATH = '.github/cadence/coverage-policy.json';

/**
 * The project a `.planning/config.json` path belongs to, as the folder holding `.planning`. Any other path is a plain
 * file, so a `--file` elsewhere is read as the file it is.
 * @param {any} file
 * @returns {string|null}
 */
export function projectDirOf(file) {
  if (typeof file !== 'string' || file === '') return null;
  const full = resolvePath(file);
  if (basename(full) !== 'config.json') return null;
  const planning = dirname(full);
  return basename(planning) === '.planning' ? dirname(planning) : null;
}

/** @param {string} p */
function realOr(p) {
  try { return realpathSync(p); } catch { return resolvePath(p); }
}

/**
 * What git says in `dir`, or null on any failure: no git, no repository, no such remote. Aimed at `dir` alone.
 * @param {string} dir @param {string[]} args
 * @returns {string|null}
 */
function gitSays(dir, args) {
  try {
    const r = spawnSync('git', args, { cwd: dir, env: localGitEnv(), encoding: 'utf8', timeout: 5000, stdio: ['ignore', 'pipe', 'ignore'] });
    return r.status === 0 ? r.stdout.trim() : null;
  } catch { return null; }
}

/**
 * The two names a project's section can sit under. `repo` is `host/owner/name` from the origin remote, the same for
 * an https and an ssh address, in lower case and without `.git`, with the project's subfolder after it when it isn't
 * the repository's top; null with no origin, or one with no host and owner. `path` is the folder's real absolute
 * path, and for a linked worktree the main worktree's, so a story worktree finds the project's own section.
 * Total: a git failure reads as no remote.
 * @param {string} dir the folder holding `.planning`
 * `linked` says the folder is a linked worktree, whose settings belong to its branch.
 * @returns {{repo: string|null, path: string, linked: boolean}}
 */
export function projectNames(dir) {
  const here = realOr(dir);
  const layout = gitSays(here, ['rev-parse', '--show-toplevel', '--git-dir', '--git-common-dir']);
  const [t, gd, cd] = layout === null ? [] : layout.split('\n');
  if (!t || !gd || !cd) return { repo: null, path: here, linked: false };
  const top = realOr(resolvePath(here, t));
  const gitDir = realOr(resolvePath(here, gd));
  const common = realOr(resolvePath(here, cd));
  // a linked worktree's git dir sits inside the common one, and the main worktree is the common dir's parent
  const main = gitDir !== common && basename(common) === '.git' ? dirname(common) : top;
  const below = relative(top, here);
  const sub = below && !below.startsWith('..') && !isAbsolute(below) ? below.split(sep).join('/') : '';
  const origin = classifyOrigin(gitSays(here, ['remote', 'get-url', 'origin']));
  const repo = origin.host && origin.slug ? `${origin.host}/${origin.slug}`.toLowerCase() + (sub ? `/${sub}` : '') : null;
  return { repo, path: sub ? join(main, sub) : main, linked: gitDir !== common };
}

/**
 * Where a project's own settings are, read off the global layer already in hand: its section (found by repo name,
 * then by folder path), a torn answer when `projects` or the section isn't an object, or its old file.
 * No git call unless the global file holds a `projects` object.
 * @param {string} repoFile the project's `.planning/config.json`, whether or not it exists
 * @param {{value: any, warning: string|null, present: boolean}|null} globalLayer
 * @returns {{kind: 'file'} | {kind: 'torn', why: string} | {kind: 'found', name: string, section: any}}
 */
export function projectLayer(repoFile, globalLayer) {
  const dir = projectDirOf(repoFile);
  if (dir === null || globalLayer === null || !globalLayer.present || !isPlainObject(globalLayer.value)
      || !Object.hasOwn(globalLayer.value, PROJECTS_KEY)) return { kind: 'file' };
  const projects = globalLayer.value[PROJECTS_KEY];
  if (!isPlainObject(projects)) {
    return { kind: 'torn', why: `config layer ${GLOBAL_CONFIG} "${PROJECTS_KEY}" is not an object, so no project section was read` };
  }
  const names = projectNames(dir);
  const name = [names.repo, names.path].find((n) => n !== null && Object.hasOwn(projects, n));
  if (name === undefined) return { kind: 'file' };
  const section = projects[name];
  if (!isPlainObject(section)) {
    return { kind: 'torn', why: `config layer ${GLOBAL_CONFIG} section for project "${name}" is not an object, so no project section was read` };
  }
  return { kind: 'found', name, section };
}

/** A global object without its sections, as a copy: `projects` is no setting, and its names hold dots. @param {any} value */
export function withoutProjects(value) {
  if (!isPlainObject(value) || !Object.hasOwn(value, PROJECTS_KEY)) return value;
  const { [PROJECTS_KEY]: _sections, ...top } = value;
  return top;
}

// --- a leftover old project file beside a section ---------------------------------------------------------------
// Once a project has a section, its old file isn't read. The one exception is a `false` to either two-yes key: a
// checkout that still holds such a file says no to that key, and a clone's other checkouts must not turn it on by
// converting first. A yes there turns nothing on, and nothing else in it counts. A file that is there but can't be read,
// parsed or taken as an object may hold that no, so it keeps both keys off: only a file that isn't there is no leftover.

/** The keys that are on only when the project and the top of the global file both say yes. */
export const BOTH_YES_KEYS = Object.freeze(['git.auto_close', 'git.guard_bypass']);

/** Nothing at that path, which is not the same as a `null` there. */
const NONE = Symbol('none');

/** @param {any} node @param {string} dotted */
function valueAt(node, dotted) {
  let cur = node;
  for (const part of dotted.split('.')) {
    if (!isPlainObject(cur) || !Object.hasOwn(cur, part)) return NONE;
    cur = cur[part];
  }
  return cur;
}

/**
 * The old project file beside a section: not there at all, its object, or there with an answer that can't be known
 * (it won't open, won't parse, or isn't a JSON object). Nothing at the path, or under something that isn't a folder, is
 * not there.
 * @param {string} repoFile
 * @returns {{kind: 'none'} | {kind: 'object', value: any} | {kind: 'unknown', why: string}}
 */
function leftoverOf(repoFile) {
  let text;
  try { text = readFileSync(repoFile, 'utf8'); }
  catch (e) {
    if (e && (e.code === 'ENOENT' || e.code === 'ENOTDIR')) return { kind: 'none' };
    return { kind: 'unknown', why: e && e.message ? e.message : String(e) };
  }
  let value;
  try { value = JSON.parse(text); } catch (e) { return { kind: 'unknown', why: e.message }; }
  return isPlainObject(value) ? { kind: 'object', value } : { kind: 'unknown', why: 'its top level is not a JSON object' };
}

/** Dotted leaf paths of an object: arrays and null are leaves. @param {any} obj @param {string} prefix @param {Record<string, any>} acc */
function leafPaths(obj, prefix, acc) {
  for (const [k, v] of Object.entries(obj)) {
    if (k === '_meta') continue;
    const path = prefix ? `${prefix}.${k}` : k;
    if (isPlainObject(v)) leafPaths(v, path, acc);
    else Object.defineProperty(acc, path, { value: v, writable: true, enumerable: true, configurable: true });
  }
  return acc;
}

/** The schema's keys, read only when a leftover file has something to compare. @returns {Record<string, any>|null} */
function schemaKeys() {
  try { return JSON.parse(readFileSync(schemaPath(join(dirname(fileURLToPath(import.meta.url)), '..', '..', 'config.schema.json')), 'utf8')).keys; }
  catch { return null; }
}

/**
 * What a leftover old file beside a section says: the two-yes keys its no keeps off, and every other setting whose value
 * there differs from the one in effect. `section` and `top` are the layers as the answer reads them, and `config` is
 * the merge with the no already applied.
 * @param {any} left the old file's object
 * @param {any} section @param {any} top @param {any} config
 * @returns {{keptOff: string[], differs: Array<{key: string, there: any, here: any}>}}
 */
function leftoverFindings(left, section, top, config) {
  /** @type {string[]} */
  const keptOff = [];
  /** @type {Array<{key: string, there: any, here: any}>} */
  const differs = [];
  /** @type {Record<string, boolean>} */
  const on = {};
  for (const key of BOTH_YES_KEYS) {
    const yes = valueAt(section, key) === true && valueAt(top, key) === true;
    const no = valueAt(left, key) === false;
    if (yes && no) keptOff.push(key);
    on[key] = yes && !no;
  }
  const leaves = leafPaths(left, '', {});
  const known = Object.keys(leaves).filter((k) => !k.startsWith('testing.') && k !== 'testing');
  if (!known.length) return { keptOff, differs };
  const schema = schemaKeys();
  if (schema === null) return { keptOff, differs };
  const here = leafPaths(config, '', {});
  for (const key of known) {
    const inSchema = Object.hasOwn(schema, key) || key === 'git.release_branch_name';
    // the global-only keys did nothing in a project file, whatever it held
    if (!inSchema || GLOBAL_ONLY_KEYS.includes(key)) continue;
    const dflt = Object.hasOwn(schema, key) && schema[key].default !== undefined ? schema[key].default : null;
    const now = BOTH_YES_KEYS.includes(key) ? on[key] : here[key] !== undefined ? here[key] : dflt;
    if (!isDeepStrictEqual(leaves[key], now)) differs.push({ key, there: leaves[key], here: now });
  }
  return { keptOff, differs };
}

/**
 * What the merge says about a leftover old project file: that it can be deleted when it differs from nothing, else what
 * it differs in and where its no is keeping a setting off.
 * @param {string} repoFile @param {string} name the section's name
 * @param {Array<{key: string, there: any, here: any}>} differs @param {string[]} keptOff
 */
function leftoverWarning(repoFile, name, differs, keptOff) {
  const where = `this project's settings are in its section "${name}" of ${GLOBAL_CONFIG}`;
  if (!differs.length && !keptOff.length) return `${repoFile} was not read: ${where}, so that file can be deleted`;
  const parts = [`${repoFile} is a leftover: ${where}, and the only thing read from it is a no to ${BOTH_YES_KEYS.join(' or ')}.`];
  if (keptOff.length) parts.push(`Its no keeps ${keptOff.join(' and ')} off in this checkout.`);
  if (differs.length) {
    parts.push(`It differs from what is in effect for ${differs.map((d) => `${d.key} (${JSON.stringify(d.there)} there, ${JSON.stringify(d.here)} here)`).join(', ')}.`);
  }
  parts.push('Delete it, or change the section to say what you want.');
  return parts.join(' ');
}

/**
 * What a leftover file that can't be checked says: both two-yes keys stay off here, and the file is named to be repaired
 * or deleted. Never the "can be deleted" sentence, since its no is not known.
 * @param {string} repoFile @param {string} name the section's name @param {string} why
 */
function uncheckedWarning(repoFile, name, why) {
  return `${repoFile} could not be checked for a no to ${BOTH_YES_KEYS.join(' or ')} (${why}), so ${BOTH_YES_KEYS.join(' and ')} `
    + `stay off in this checkout: this project's settings are in its section "${name}" of ${GLOBAL_CONFIG}. `
    + 'Repair that file or delete it.';
}

// one layer's read for bothLayers: an empty path is a layer that isn't there
/** @param {string} file */
const readOne = (file) => (file ? readLayer(file) : { value: null, warning: null, present: false });

/**
 * One layer's answer for a dotted key path: `unset` for an absent file, `unreadable` for one that won't read or parse
 * or isn't a JSON object, `set` only for an explicit `true`.
 * @param {{value: any, warning: string|null, present: boolean}} layer
 * @param {string[]} path
 * @returns {LayerState}
 */
function layerState(layer, path) {
  if (layer.warning !== null) return 'unreadable';
  if (!layer.present) return 'unset';
  let node = layer.value;
  if (!isPlainObject(node)) return 'unreadable';
  for (const part of path) {
    if (!isPlainObject(node) || !Object.hasOwn(node, part)) return 'unset';
    node = node[part];
  }
  return node === true ? 'set' : 'unset';
}

/**
 * The both-layer opt-in read: does the project's own layer at `dir` (its section of the global file, else its old
 * `.planning/config.json`) and the top of the global config each set every key in `keys` to an explicit `true`? Each
 * layer is read once, raw and never merged, since the merge skips a torn layer where this answer has to withhold.
 * With a section in use, a leftover old file that says an explicit `false` to a key keeps it off: the project's `repo`
 * then reads `overruled`. A yes there, and any other setting in it, counts for nothing. A leftover that is there but
 * can't be read, parsed or taken as an object keeps a key off when the section and the top both say yes: `unchecked`.
 * Total: never throws, whatever `dir` is. `on` is true only when `repo` and `global` are both `set` and are different
 * layers; `shared` means they're one file, and then `global` reads `unset`. A `projects` or a section that isn't an
 * object makes the project's own answer `unreadable`.
 * @param {string} dir repo/planning root
 * @param {string[]} keys dotted key paths
 * @returns {{shared: boolean, repoFile: string, globalFile: string, keys: Record<string, {on: boolean, repo: LayerState, global: LayerState}>}}
 */
export function bothLayers(dir, keys) {
  let repoFile = '';
  try { repoFile = join(dir, '.planning', 'config.json'); } catch { /* non-string dir */ }
  const shared = sharesGlobal(repoFile);
  const globalLayer = shared ? null : readOne(GLOBAL_CONFIG);
  const project = shared ? { kind: /** @type {const} */ ('file') } : projectLayer(repoFile, globalLayer);
  const repoLayer = project.kind === 'found' ? { value: project.section, warning: null, present: true }
    : project.kind === 'torn' ? { value: null, warning: project.why, present: false }
      : readOne(repoFile);
  // a leftover old file's no is the one thing in it that still counts
  const leftover = project.kind === 'found' ? leftoverOf(repoFile) : { kind: /** @type {const} */ ('none') };
  /** @type {Record<string, {on: boolean, repo: LayerState, global: LayerState}>} */
  const answers = {};
  for (const key of keys) {
    const path = key.split('.');
    const state = layerState(repoLayer, path);
    const global = globalLayer === null ? 'unset' : layerState(globalLayer, path);
    const overruled = state === 'set' && leftover.kind === 'object' && BOTH_YES_KEYS.includes(key) && valueAt(leftover.value, key) === false;
    const unchecked = state === 'set' && global === 'set' && leftover.kind === 'unknown' && BOTH_YES_KEYS.includes(key);
    answers[key] = { on: state === 'set' && global === 'set' && !overruled && !unchecked,
      repo: overruled ? 'overruled' : unchecked ? 'unchecked' : state, global };
  }
  return { shared, repoFile, globalFile: GLOBAL_CONFIG, keys: answers };
}

/**
 * Is this path the user-global file wearing another name? The one "shared layer" question, asked of a repo layer.
 * @param {string} file
 */
export const sharesGlobal = (file) => layerIdentity(file) !== null && layerIdentity(file) === layerIdentity(GLOBAL_CONFIG);

// a policy was accepted when testing.scope is one of these; one predicate so the merge and readTestingPolicy agree
// hand-maintained, not read off the schema, since git-guard's PreToolUse hook runs this
export const ACCEPTED_TEST_SCOPES = Object.freeze(['focused', 'integrated', 'thorough']);
/** @param {any} v */
export const isAcceptedTestScope = (v) => typeof v === 'string' && ACCEPTED_TEST_SCOPES.includes(v);

/**
 * Merge the global and repo layers (repo wins) into {config, source, warnings}. A layer that fails to parse or isn't
 * an object is skipped and named in `warnings` (#45.3). Defaults are the caller's concern.
 *
 * The repo layer is the project's section of the global file when `repoFile` is a `.planning/config.json` and the
 * global file holds a section for that project, and the old file otherwise. The two are never merged: a project with
 * a section and an old file reads the section, and `scopeWarnings` says the old file can go. A `projects` or a section
 * that isn't an object leaves the project's own answer unknown, so the global file is named in `tornLayers`.
 *
 * `layers` keeps each validated layer, since a repo-only key must know which file carried it. One file resolving as
 * both layer paths is read once and collapses to the repo slot; `asGlobal` says which was meant. `projects` is taken
 * off the top level first, so it reaches no layer, no merged config and no key check. `section` is the name of the
 * section the repo layer came from, or null.
 *
 * `scopeWarnings` and `tornLayers` are separate fields, so an ignored key never reads as a torn layer.
 * The `testing` section is stripped from the global object by name.
 * @param {string} repoFile
 * @param {{asGlobal?: boolean}} [opts]
 */
export function mergeLayers(repoFile, opts = {}) {
  // identity before either read: a symlink or relative spelling of one file was read and diagnosed twice
  const gid = layerIdentity(GLOBAL_CONFIG);
  const rid = layerIdentity(repoFile);
  const shared = gid !== null && rid !== null && gid === rid;
  const global = shared ? null : readLayer(GLOBAL_CONFIG);
  const asGlobal = !!(opts && opts.asGlobal);
  // a plain file is read as the file it is: the global file under another name, the asGlobal read, a --file elsewhere
  const project = asGlobal || shared ? { kind: /** @type {const} */ ('file') } : projectLayer(repoFile, global);
  const found = project.kind === 'found';
  const repo = found ? { value: project.section, warning: null, present: true } : readLayer(repoFile);
  // the file a repo-layer warning names: the section's home, or the old file
  const repoLabel = found ? `${GLOBAL_CONFIG} (project section "${project.name}")` : repoFile;
  const layers = [];
  const warnings = [global ? global.warning : null, repo.warning].filter(Boolean);
  // the same four places on the class channel: the file behind each warning and never its wording
  const tornLayers = [];
  if (global && global.warning) tornLayers.push(GLOBAL_CONFIG);
  if (repo.warning) tornLayers.push(repoFile);
  if (project.kind === 'torn') {
    warnings.push(project.why);
    tornLayers.push(GLOBAL_CONFIG);
  }
  let globalValue = global ? global.value : null;
  let repoValue = repo.value;
  if (global && global.present && !isPlainObject(globalValue)) {
    warnings.push(`config layer ${GLOBAL_CONFIG} top-level is not an object; skipped`);
    tornLayers.push(GLOBAL_CONFIG);
    globalValue = null;
  }
  if (repo.present && !isPlainObject(repoValue)) {
    warnings.push(`config layer ${repoFile} top-level is not an object; skipped`);
    tornLayers.push(repoFile);
    repoValue = null;
  }
  // before anything else looks at either: the sections are not settings, and each name holds dots
  globalValue = withoutProjects(globalValue);
  if (shared) repoValue = withoutProjects(repoValue);
  // a dotted key is never a setting, in either layer: dropped before anything is published or merged, so get,
  // layers and every merged reader see the same layer, and named so validate-minded users find it
  /** @type {string[]} */
  const dottedWarnings = [];
  /** @param {any} layer @param {string} file */
  const noDots = (layer, file) => {
    const paths = dottedKeyPaths(layer);
    for (const p of paths) dottedWarnings.push(dottedKeyWarning(p, file));
    return paths.length ? withoutDottedKeys(layer) : layer;
  };
  globalValue = noDots(globalValue, GLOBAL_CONFIG);
  repoValue = noDots(repoValue, repoLabel);
  // what the file or section holds, before the testing policy goes in: the one a writer spreads back
  const stored = repoValue || null;
  const scopeWarnings = dottedWarnings;
  // the testing policy is the policy file's alone. An old project file's own `testing` object is read as today until
  // it is converted, and a `testing` anywhere else counts for nothing
  const root = asGlobal || shared ? null : projectDirOf(repoFile);
  const ownTesting = !found && isPlainObject(repoValue) && isPlainObject(repoValue.testing);
  /** @type {{file: string, damage: string|null}|null} */
  let policy = null;
  let testingFrom = repoLabel;
  if (root !== null && !ownTesting) {
    if (isPlainObject(repoValue) && Object.hasOwn(repoValue, 'testing')) {
      if (repoValue.testing !== null) {
        scopeWarnings.push(`config section "testing" in ${repoLabel} was ignored: the testing policy lives in `
          + `${POLICY_PATH} under the project root, and no config file holds a copy`);
      }
      const { testing: _ignored, ...rest } = repoValue;
      repoValue = rest;
    }
    const file = join(root, POLICY_PATH);
    const read = readLayer(file);
    policy = { file, damage: null };
    if (read.warning !== null || (read.present && !isPlainObject(read.value))) {
      const why = read.warning !== null ? read.warning.replace(/^.*skipped: /, '') : 'its top level is not an object';
      policy.damage = `the testing policy ${file} could not be read as a JSON object (${why}), `
        + 'so whether a policy was accepted is unknown';
      scopeWarnings.push(policy.damage);
    } else if (read.present) {
      repoValue = { ...(repoValue || {}), testing: noDots(read.value, file) };
      testingFrom = file;
    }
  }
  if (globalValue) layers.push('global');
  if (repoValue) layers.push('repo');
  // both paths are one file, so the label follows what the caller addressed, not the filesystem
  const sharedSource = opts && opts.asGlobal ? 'global' : 'repo';
  // the keys a tracked file must not choose are removed from the merge; layers.repo keeps the parsed content
  const scoped = opts && opts.asGlobal
    ? { layer: repoValue, warnings: [] }
    : stripGlobalOnly(repoValue, repoLabel);
  scopeWarnings.push(...scoped.warnings);
  // the global object the merge consumes has no testing section; layers.global is untouched
  let globalForMerge = globalValue;
  if (global && globalValue && Object.hasOwn(globalValue, 'testing')) {
    const { testing, ...rest } = globalValue;
    globalForMerge = rest;
    if (testing !== null) {
      scopeWarnings.push(`config section "testing" in ${GLOBAL_CONFIG} was ignored: the testing policy lives in `
        + `${POLICY_PATH} under the project root, and no config file holds a copy`);
    }
  }
  let config = deepMerge(globalForMerge || {}, scoped.layer || {});
  // the old file isn't read once the section is, except for a no to a two-yes key; say so, and what differs
  if (found) {
    const left = leftoverOf(repoFile);
    if (left.kind === 'unknown') {
      // its no can't be known, so a key the section and the top both say yes to stays off
      for (const key of BOTH_YES_KEYS) {
        if (valueAt(repoValue, key) !== true || valueAt(globalValue, key) !== true) continue;
        const [outer, inner] = key.split('.');
        config = deepMerge(config, { [outer]: { [inner]: false } });
      }
      scopeWarnings.push(uncheckedWarning(repoFile, project.name, left.why));
    } else if (left.kind === 'object') {
      const { keptOff, differs } = leftoverFindings(left.value, repoValue, globalValue, config);
      // the two-yes keys are `section.name`, so the no is laid over the merge as that pair
      for (const key of keptOff) {
        const [outer, inner] = key.split('.');
        config = deepMerge(config, { [outer]: { [inner]: false } });
      }
      scopeWarnings.push(leftoverWarning(repoFile, project.name, differs, keptOff));
    }
  }
  if (!asGlobal && repoValue && isPlainObject(repoValue.testing) && repoValue.testing.scope != null
      && !isAcceptedTestScope(repoValue.testing.scope)) {
    scopeWarnings.push(`config key "testing.scope" is ${JSON.stringify(repoValue.testing.scope)} in ${testingFrom}, `
      + 'which is not focused, integrated or thorough, so no testing policy is accepted');
  }
  return {
    config,
    source: layers.length ? (shared ? sharedSource : layers.join('+')) : 'defaults',
    layers: { global: globalValue || null, repo: repoValue || null },
    // two different broken layers still get one entry each, and a caller pushing its own strings never doubles one
    warnings: [...new Set(warnings)],
    scopeWarnings,
    // de-duplicated for the same reason: a file that resolves as both layer paths is one torn layer, not two
    tornLayers: [...new Set(tornLayers)],
    section: found ? project.name : null,
    stored,
    // the project's policy file, and why it can't be read as a JSON object (null when it can, or isn't there)
    policy,
  };
}

/**
 * The one read of the testing policy keys: the merged `testing` section, the two forge keys the policy checks
 * address, whether the accepted-scope predicate holds, a scope outside it, and the merge's `warnings` and
 * `tornLayers`. It's here, not a new file, so self-verify's merge census keeps its count.
 *
 * The policy is the project's policy file, so a damaged one is reported as a torn layer here: a file that is there
 * but isn't a JSON object must never read as "no policy accepted". `mergeLayers` keeps it out of its own
 * `tornLayers`, since a damaged testing file mustn't make the guard ask on every push. `layerWarnings` and
 * `layerTorn` are the merge's own, without the policy file's damage.
 *
 * `testing` has no schema defaults applied (this file reads no schema): a key nobody set is absent. `accepted`
 * reads the repo layer's scope.
 * @param {string} file
 */
export function readTestingPolicy(file) {
  const { config, layers, warnings, tornLayers, policy } = mergeLayers(file);
  const repoTesting = layers.repo && layers.repo.testing;
  const scope = isPlainObject(repoTesting) ? repoTesting.scope : null;
  const damage = policy && policy.damage ? policy : null;
  return {
    testing: isPlainObject(config.testing) ? config.testing : {},
    forgeProvider: isPlainObject(config.git) && config.git.forge_provider !== undefined ? config.git.forge_provider : null,
    forgeRepo: isPlainObject(config.git) && config.git.forge_repo !== undefined ? config.git.forge_repo : null,
    accepted: isAcceptedTestScope(scope),
    invalidScope: scope === null || scope === undefined || isAcceptedTestScope(scope) ? null : scope,
    warnings: damage ? [...warnings, /** @type {string} */ (damage.damage)] : warnings,
    tornLayers: damage ? [...tornLayers, damage.file] : tornLayers,
    layerWarnings: warnings,
    layerTorn: tornLayers,
  };
}

/**
 * The same answer for the policy file's text at a commit: `text` is the file there, or null when the commit has none.
 * The forge keys and the unreadable layers are the ones of a read made now (`local`, a readTestingPolicy answer).
 * @param {string|null} text
 * @param {string} file the policy file's name, for a damaged one
 * @param {ReturnType<typeof readTestingPolicy>} local
 */
export function testingPolicyAt(text, file, local) {
  /** @type {any} */
  let value = null;
  let damage = null;
  if (text !== null) {
    try { value = JSON.parse(text); } catch (e) { damage = /** @type {Error} */ (e).message; }
    if (damage === null && !isPlainObject(value)) damage = 'its top level is not an object';
  }
  const testing = damage === null && isPlainObject(value) ? value : {};
  const scope = testing.scope;
  const message = damage === null ? [] : [`the testing policy ${file} at that commit could not be read as a JSON object (${damage}), so whether a policy was accepted is unknown`];
  return {
    testing,
    forgeProvider: local.forgeProvider,
    forgeRepo: local.forgeRepo,
    accepted: isAcceptedTestScope(scope),
    invalidScope: scope === null || scope === undefined || isAcceptedTestScope(scope) ? null : scope,
    warnings: [...local.layerWarnings, ...message],
    tornLayers: damage === null ? local.layerTorn : [...local.layerTorn, file],
  };
}
