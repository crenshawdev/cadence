// @ts-check
// config-convert.mjs - the first Cadence command run in a project moves its old .planning/config.json into the
// project's section of the user's one config file. Every setting then answers the same as before: the section holds
// what the top of the file doesn't already give, the testing policy goes to its policy file, and what Cadence no
// longer reads is named and dropped. A conversion that can't be done as it stands, or can't finish, leaves both files
// as they were, and the command goes on reading the old file.
// agile.mjs, config.mjs and route.mjs call it before they read settings. A reader never converts: git-guard is a hook.
// CADENCE_CONVERT=off keeps a call from converting: the preview's scratch copies read the state as it is, and tests read an old file in place.
'use strict';

import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, realpathSync } from 'node:fs';
import { dirname, isAbsolute, join, relative, resolve as resolvePath } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { GLOBAL_CONFIG, PROJECTS_KEY, POLICY_PATH, bothLayers, deepMerge, isPlainObject, layerIdentity, projectDirOf, projectNames, readLayer, sharesGlobal, withoutProjects } from './config-merge.mjs';
import { flatten } from './config-layers.mjs';
import { GLOBAL_ONLY_KEYS, dottedKeyPaths, stripGlobalOnly, withoutDottedKeys } from './global-only-keys.mjs';
import { atomicWrite, durableWrite, makeDir, unlinkFile, withPlanningFileLock } from './planning-store.mjs';
import { localGitEnv } from './publish-authorization.mjs';
import { RETIRED_KEYS } from './retired-keys.mjs';
import { setNotice } from './seam-io.mjs';
import { schemaPath } from './test-seam.mjs';
import { fill, writePolicy } from '../planning/testing-policy.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const SCHEMA_PATH = schemaPath(join(HERE, '..', '..', 'config.schema.json'));

/** The keys that are on only when the project and the top of the file both say yes. */
const BOTH_YES = Object.freeze(['git.auto_close', 'git.guard_bypass']);
/** Code reads whether these were written at all, so a written value stays when the top has none, even the default. */
const PRESENCE = Object.freeze(['review.reviewers', 'review.triggers.plan.gate', 'git.protected_branches']);
/** Not in the schema, but still read from the project's layer. */
const EXTRA_KEYS = Object.freeze(['git.release_branch_name']);

/** The value at a dotted path, or undefined. @param {any} from @param {string} path */
const at = (from, path) => path.split('.').reduce((v, k) => (isPlainObject(v) && Object.hasOwn(v, k) ? v[k] : undefined), from);

/** @param {any} root @param {string} dotted @param {any} value */
function put(root, dotted, value) {
  const parts = dotted.split('.');
  let node = root;
  for (const part of parts.slice(0, -1)) {
    if (!isPlainObject(node[part])) Object.defineProperty(node, part, { value: {}, writable: true, enumerable: true, configurable: true });
    node = node[part];
  }
  Object.defineProperty(node, parts[parts.length - 1], { value, writable: true, enumerable: true, configurable: true });
}

/**
 * What `config.mjs get` answers for each key: the merged value, else the schema's default.
 * @param {any} top the top of the user's file as the merge reads it
 * @param {any} layer the project's own layer
 * @param {Record<string, any>} schema
 * @returns {Record<string, any>}
 */
function valuesIn(top, layer, schema) {
  const merged = flatten(deepMerge(top, stripGlobalOnly(layer, 'x').layer), '', {});
  /** @type {Record<string, any>} */
  const out = {};
  for (const key of [...Object.keys(schema), ...EXTRA_KEYS]) {
    const dflt = Object.hasOwn(schema, key) && schema[key].default !== undefined ? schema[key].default : null;
    out[key] = merged[key] !== undefined ? merged[key] : dflt;
  }
  return out;
}

/**
 * A layer with its `testing` section replaced by `testing`, as the merge reads it, or left without one.
 * @param {any} layer @param {any} testing
 */
function withTesting(layer, testing) {
  const { testing: _own, ...rest } = layer;
  return testing === undefined ? rest : { ...rest, testing };
}

/**
 * Work out the conversion: the section, the policy to write, what is dropped, and whether every setting answers the
 * same. Pure: nothing is read or written here. `beforeOn` is each both-yes key's answer from the files as they are.
 * @param {{oldObj: any, topObj: any, schema: Record<string, any>, policy: {exists: boolean, value: any, readable: boolean},
 *   beforeOn: Record<string, boolean>}} input
 * @returns {{ok: true, section: any, policyToWrite: any, dropped: string[], leftOut: string[]} | {ok: false, why: string}}
 */
export function planConversion({ oldObj, topObj, schema, policy, beforeOn }) {
  const { testing: _topTesting, ...topForMerge } = withoutDottedKeys(withoutProjects(topObj));
  const topLeaves = flatten(topForMerge, '', {});
  const leaves = flatten(withoutDottedKeys(oldObj), '', {});
  const oldTesting = isPlainObject(oldObj.testing) ? oldObj.testing : null;
  const defaultOf = (/** @type {string} */ key) => (Object.hasOwn(schema, key) && schema[key].default !== undefined ? schema[key].default : null);

  /** @type {string[]} */
  const dropped = dottedKeyPaths(oldObj);
  /** @type {string[]} */
  const leftOut = [];
  const section = {};
  // a `testing` that isn't an object counts for nothing, as the merge reads it
  if (Object.hasOwn(oldObj, 'testing') && oldObj.testing !== null && oldTesting === null) dropped.push('testing');
  for (const [path, value] of Object.entries(leaves)) {
    if (path === 'testing' || path.startsWith('testing.')) continue;
    if (!Object.hasOwn(schema, path) && !EXTRA_KEYS.includes(path)) {
      dropped.push(Object.hasOwn(RETIRED_KEYS, path) ? `${path} (retired)` : path);
      continue;
    }
    // these did nothing in a project file, whatever they held; a null is what an old template wrote, and is no news
    if (GLOBAL_ONLY_KEYS.includes(path)) {
      if (value !== null) leftOut.push(path);
      continue;
    }
    if (BOTH_YES.includes(path)) {
      // only a yes is ever kept, and only when it did something: with no yes in the section the key is off either way
      if (value !== true) continue;
      if (beforeOn[path]) put(section, path, value);
      else leftOut.push(`${path} (its yes did nothing: the top of your file didn't say yes)`);
      continue;
    }
    const without = topLeaves[path] !== undefined ? topLeaves[path] : defaultOf(path);
    const keep = path === 'git.release_files'
      || (PRESENCE.includes(path) && !Object.hasOwn(topLeaves, path))
      || !isDeepStrictEqual(value, without);
    if (keep) put(section, path, value);
  }

  // the testing policy goes to its policy file, which is written only when there is none yet
  /** @type {any} */
  let policyToWrite = null;
  /** @type {any} */
  let testingBefore = policy.exists && policy.readable ? policy.value : undefined;
  /** @type {any} */
  let testingAfter = testingBefore;
  if (oldTesting !== null) {
    testingBefore = oldTesting;
    if (policy.exists && !policy.readable) {
      return { ok: false, why: `${POLICY_PATH} can't be read as a JSON object, so the testing settings can't be moved there; repair it, then run /cad-config --testing` };
    }
    if (policy.exists) {
      const mine = fill(oldTesting);
      const theirs = fill(policy.value);
      const differ = Object.keys(schema).filter((k) => k.startsWith('testing.')).map((k) => k.slice('testing.'.length))
        .filter((k) => !isDeepStrictEqual(at(mine, k), at(theirs, k)));
      if (differ.length) {
        const lines = differ.map((k) => `testing.${k} is ${JSON.stringify(at(mine, k))} in .planning/config.json and ${JSON.stringify(at(theirs, k))} in ${POLICY_PATH}`);
        return { ok: false, why: `the testing settings differ from ${POLICY_PATH}, which CI enforces and is never overwritten: ${lines.join('; ')}. `
          + 'Settle them with /cad-config --testing, which writes both copies, and the next command converts' };
      }
    } else if (!isDeepStrictEqual(fill(oldTesting), fill({}))) {
      policyToWrite = oldTesting;
      testingAfter = fill(oldTesting);
    } else {
      testingAfter = undefined;
    }
  }

  // every setting has to answer what it answered, and each both-yes key has to be on exactly when it was
  const before = valuesIn(topForMerge, withTesting(oldObj, testingBefore), schema);
  const after = valuesIn(topForMerge, withTesting(section, testingAfter), schema);
  const changed = Object.keys(before).filter((key) => (BOTH_YES.includes(key)
    ? (at(section, key) === true && at(topForMerge, key) === true) !== (beforeOn[key] === true)
    : !isDeepStrictEqual(before[key], after[key])));
  if (changed.length) return { ok: false, why: `these settings would answer differently once moved: ${changed.join(', ')}` };
  return { ok: true, section, policyToWrite, dropped: [...new Set(dropped)], leftOut: [...new Set(leftOut)] };
}

/** The policy file in the project: whether it is there, and what it holds when it reads as a JSON object. @param {string} root */
function readPolicyFile(root) {
  const file = join(root, POLICY_PATH);
  if (!existsSync(file)) return { file, exists: false, readable: true, value: undefined };
  const read = readLayer(file);
  const readable = read.warning === null && isPlainObject(read.value);
  return { file, exists: true, readable, value: readable ? read.value : undefined };
}

/** Does git track this file? @param {string} root @param {string} file */
function tracked(root, file) {
  const r = spawnSync('git', ['-C', root, 'ls-files', '--error-unmatch', '--', file], { env: localGitEnv(), stdio: 'ignore', timeout: 5000 });
  return r.status === 0;
}

/**
 * The backup's path: `config.json.bak`, or the next free name when another file is there. A file there with the same
 * bytes is this backup, left by a run that was cut off.
 * @param {string} file @param {Buffer} bytes
 */
function backupPath(file, bytes) {
  for (let n = 0; ; n++) {
    const candidate = n === 0 ? `${file}.bak` : `${file}.bak.${n}`;
    if (!existsSync(candidate)) return { path: candidate, made: false };
    if (readFileSync(candidate).equals(bytes)) return { path: candidate, made: true };
  }
}

/**
 * Is the project's `.planning` its own folder? A symlink there, or any path that resolves anywhere but under the project's
 * real folder, is another project's settings. A link higher up, such as a symlinked home folder, moves both sides alike.
 * @param {string} dir
 */
function ownPlanning(dir) {
  try { return realpathSync(join(dir, '.planning')) === join(realpathSync(dir), '.planning'); } catch { return false; }
}

/**
 * Move the project's old `.planning/config.json` into its section of the user's file, when that can be done as it
 * stands. What the user is told is handed to the next emit, so the command shows it once.
 * @param {string} given the project's `.planning/config.json`
 * @returns {{converted: boolean, skipped?: string}}
 */
export function convertProject(given) {
  // named by its full path wherever the user is told about it
  const repoFile = resolvePath(given);
  const skip = (/** @type {string} */ why) => ({ converted: false, skipped: why });
  // the preview's scratch copies read the real state and must not move it
  if (process.env.CADENCE_CONVERT === 'off') return skip('off');
  const dir = projectDirOf(repoFile);
  if (dir === null || !existsSync(repoFile)) return skip('no-file');
  if (sharesGlobal(repoFile) || !isAbsolute(GLOBAL_CONFIG)) return skip('no-global');
  // a `.planning` that is somebody else's folder: converting would store their settings under this project and delete their file
  if (!ownPlanning(dir)) return skip('linked-planning');
  const names = projectNames(dir);
  // a linked worktree's copy belongs to its branch
  if (names.linked) return skip('worktree');
  const target = layerIdentity(GLOBAL_CONFIG);
  if (target === null) return skip('no-global');
  let schema;
  try { schema = JSON.parse(readFileSync(SCHEMA_PATH, 'utf8')).keys; } catch { return skip('schema'); }
  const home = names.repo ?? names.path;

  /** What the two files hold now, or why this project is read in place. @returns {any} */
  const gather = () => {
    let oldBytes;
    try { oldBytes = readFileSync(repoFile); } catch { return { skip: 'no-file' }; }
    let oldObj;
    try { oldObj = JSON.parse(oldBytes.toString('utf8')); } catch { return { skip: 'torn' }; }
    if (!isPlainObject(oldObj)) return { skip: 'torn' };
    /** @type {Buffer|null} */
    let globalBytes = null;
    // a parent that is a file holds no file, and the write below says why it can't make one
    try { globalBytes = readFileSync(target); } catch (e) { if (!['ENOENT', 'ENOTDIR'].includes(/** @type {any} */ (e).code)) return { skip: 'torn' }; }
    let topObj = {};
    if (globalBytes !== null) {
      try { topObj = JSON.parse(globalBytes.toString('utf8')); } catch { return { skip: 'torn' }; }
      if (!isPlainObject(topObj)) return { skip: 'torn' };
    }
    const sections = Object.hasOwn(topObj, PROJECTS_KEY) ? topObj[PROJECTS_KEY] : {};
    if (!isPlainObject(sections)) return { skip: 'torn' };
    if ([names.repo, names.path].some((n) => n !== null && Object.hasOwn(sections, n))) return { skip: 'sectioned' };
    return { oldBytes, oldObj, globalBytes, topObj, sections };
  };
  /** @param {any} got @returns {{policy: ReturnType<typeof readPolicyFile>, plan: any}} */
  const planFor = (got) => {
    const policy = readPolicyFile(dir);
    const own = bothLayers(dir, [...BOTH_YES]);
    const beforeOn = Object.fromEntries(BOTH_YES.map((k) => [k, own.keys[k].on]));
    return { policy, plan: planConversion({ oldObj: got.oldObj, topObj: got.topObj, schema, policy, beforeOn }) };
  };
  /** @param {string} message @param {Record<string, any>} [extra] */
  const tell = (message, extra) => setNotice({ warnings: [message], extra });

  const first = gather();
  if (first.skip) return skip(first.skip);
  const early = planFor(first);
  if (!early.plan.ok) {
    tell(`${repoFile} was not moved into ${GLOBAL_CONFIG}, and this command read it as it is: ${early.plan.why}.`);
    return skip('refused');
  }

  const failed = (/** @type {string} */ why) => {
    tell(`${repoFile} could not be moved into ${GLOBAL_CONFIG}, so it was left as it was and this command read it: ${why}`);
    return skip('failed');
  };
  /** @type {any} */
  let result;
  try {
    makeDir(dirname(target));
    const locked = withPlanningFileLock(target, () => {
      /** @type {Array<() => void>} */
      const undo = [];
      try {
        // read again inside the lock: another project may have saved since, or a second run may have converted this one
        const got = gather();
        if (got.skip) return { skipped: got.skip };
        const { policy, plan } = planFor(got);
        if (!plan.ok) return { refused: plan.why };
        const bak = backupPath(repoFile, got.oldBytes);
        if (!bak.made) {
          durableWrite(bak.path, got.oldBytes);
          undo.push(() => unlinkFile(bak.path));
        }
        if (plan.policyToWrite !== null) {
          undo.push(() => unlinkFile(policy.file));
          writePolicy(dir, plan.policyToWrite);
        }
        const whole = { ...got.topObj };
        const sections = { ...got.sections };
        Object.defineProperty(sections, home, { value: plan.section, writable: true, enumerable: true, configurable: true });
        Object.defineProperty(whole, PROJECTS_KEY, { value: sections, writable: true, enumerable: true, configurable: true });
        undo.push(() => { if (got.globalBytes === null) unlinkFile(target); else atomicWrite(target, got.globalBytes); });
        atomicWrite(target, JSON.stringify(whole, null, 2) + '\n');
        const isTracked = tracked(dir, relative(dir, repoFile));
        unlinkFile(repoFile);
        return { plan, backup: bak.path, tracked: isTracked, policyWritten: plan.policyToWrite !== null ? policy.file : null };
      } catch (e) {
        // put everything back while the lock is still held: a save by another project in a gap would be written over
        for (const step of undo.reverse()) { try { step(); } catch { /* it was never made, or is already gone */ } }
        return { failed: /** @type {Error} */ (e).message };
      }
    });
    if (locked.ok === false) return failed(locked.detail);
    result = locked.value;
  } catch (e) {
    return failed(/** @type {Error} */ (e).message);
  }
  if (result.failed) return failed(result.failed);
  if (result.skipped) return skip(result.skipped);
  if (result.refused) {
    tell(`${repoFile} was not moved into ${GLOBAL_CONFIG}, and this command read it as it is: ${result.refused}.`);
    return skip('refused');
  }

  const { plan, backup, tracked: isTracked, policyWritten } = result;
  const parts = [`Moved this project's settings out of ${repoFile} into its section "${home}" of ${GLOBAL_CONFIG}, which now holds every Cadence setting. The original is kept at ${backup}.`];
  if (isTracked) {
    parts.push(`git tracks ${repoFile}, so its removal has to be committed: Cadence's merges refuse uncommitted changes. `
      + 'Before you commit it, everyone else on this project and your other machines should run a Cadence command here: '
      + 'the section is only in your file, so whoever pulls that commit first falls back to their top and the defaults '
      + '(the old file is still in git\'s history).');
  }
  if (policyWritten !== null) parts.push(`The testing settings went to ${policyWritten}, which CI reads: commit it too.`);
  if (plan.dropped.length) parts.push(`Left out because Cadence no longer uses them: ${plan.dropped.join(', ')}.`);
  if (plan.leftOut.length) parts.push(`Left out because they did nothing in a project file: ${plan.leftOut.join(', ')}.`);
  if (plan.dropped.some((/** @type {string} */ k) => k.startsWith('stakes'))) {
    parts.push('`stakes` was one of them: run /cad-config --roles to set the models and efforts it stood for.');
  }
  tell(parts.join(' '), { converted: {
    from: repoFile, to: GLOBAL_CONFIG, section: home, backup, removed: true, tracked: isTracked, policy: policyWritten,
    dropped: plan.dropped, left_out: plan.leftOut,
  } });
  return { converted: true };
}

/**
 * The call every command that reads settings makes first: convert the project at `repoFile` when it is due.
 * Never throws, and never stops the command: a project that can't be converted is read as it is.
 * @param {string} repoFile
 */
export function convertFor(repoFile) {
  try { return convertProject(repoFile); } catch { return { converted: false, skipped: 'error' }; }
}
