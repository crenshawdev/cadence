// @ts-check
// agile-setup.mjs - which of a project's setup questions are still open, in the order a first /cad-agile run asks them
'use strict';

import { existsSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { dirname, join, relative, resolve } from 'node:path';
import { agileDir, backlogFile, epicFile, requirementsFile, sprintFile, storyRecord, tagSafeVersion } from './agile-paths.mjs';
import { atomicWrite, makeDir, recordsPath, statePath } from './planning-store.mjs';
import { boundedRun } from './bounded-run.mjs';
import { isBranchName } from './config-value.mjs';
import { deepMerge, isAcceptedTestScope, isPlainObject } from './config-merge.mjs';
import { forgeRecordComplete } from './forge-decision.mjs';
import { saveProjectSettings } from './project-section.mjs';
import { resolveProtectedBranches } from './protected-branches.mjs';
import { answeredSurfaces } from './surface-scan.mjs';

/** @typedef {'reviewers' | 'forge' | 'surfaces' | 'git_identity' | 'records' | 'testing'} SetupQuestion */

/** @param {any} root @param {string[]} path */
function at(root, ...path) {
  return path.reduce((v, key) => (isPlainObject(v) ? v[key] : undefined), root);
}

// the sprint and fix branches Cadence makes carry these, so a release branch under one would be adopted or refused as theirs,
// and the bare `cadence` would hold the ref those names sit under, so git could make none of them
const OWN_PREFIXES = Object.freeze(['cadence/sprint-', 'cadence/fix-']);

/**
 * The repository layer's release branch name when it passes `isBranchName` but can't be used: a protected branch, at any place in
 * the merged list (merges into it are by script, where the commit hook's rail never sees them), or one of Cadence's own names, or the folder they sit in.
 * @param {{layers: {global?: any, repo: any}}} merged what `mergeLayers` answered
 * @returns {{name: string, why: 'protected' | 'cadence'} | null}
 */
export function unusableReleaseBranch({ layers }) {
  const name = at(layers.repo, 'git', 'release_branch_name');
  if (!isBranchName(name)) return null;
  const git = at(deepMerge(layers.global || {}, layers.repo || {}), 'git');
  if (resolveProtectedBranches(git).includes(name)) return { name, why: 'protected' };
  return OWN_PREFIXES.some((p) => name.startsWith(p) || p.startsWith(`${name}/`)) ? { name, why: 'cadence' } : null;
}

/**
 * The release branch's name: the repository layer's own value when it passes `isBranchName` and `unusableReleaseBranch` doesn't
 * name it, else null. The one reader of it, so setup, the branch advice, the land and the branch calls all agree on what "answered" means.
 * @param {{layers: {global?: any, repo: any}}} merged what `mergeLayers` answered
 * @returns {string | null}
 */
export function answeredReleaseBranch({ layers }) {
  const name = at(layers.repo, 'git', 'release_branch_name');
  return isBranchName(name) && unusableReleaseBranch({ layers }) === null ? name : null;
}

// every release gets its own branch, release/v<number>, named when the first step after a release asks for the version
export const RELEASE_PREFIX = 'release/';
const RELEASE_VERSION = /^v[0-9]/;

/** Is this a version a release branch can carry: v then the number, and one git takes as a tag. @param {unknown} v */
export function releaseVersionOk(v) {
  return typeof v === 'string' && RELEASE_VERSION.test(v) && tagSafeVersion(v) && isBranchName(`${RELEASE_PREFIX}${v}`);
}

/** The version a release branch's name carries, null for a name that isn't release/v<number>. @param {string | null} name */
export function releaseVersionOf(name) {
  if (typeof name !== 'string' || !name.startsWith(RELEASE_PREFIX)) return null;
  const v = name.slice(RELEASE_PREFIX.length);
  return releaseVersionOk(v) ? v : null;
}

/**
 * The questions no layer answers, in the order they're asked. Testing is last because an answered surface is one of the
 * places its policy tests harder. "Answered" is read off the config, never off a flag saying setup ran.
 * @param {{config: any, layers: {repo: any}}} merged what `mergeLayers` answered
 * @param {boolean} identified whether git can name who commits
 * @param {boolean} [recordsIgnored] whether git's ignore rules cover the agile records
 * @returns {SetupQuestion[]}
 */
export function openQuestions(merged, identified, recordsIgnored = false) {
  const { config } = merged;
  /** @type {[SetupQuestion, boolean][]} */
  const questions = [
    ['reviewers', at(config, 'review', 'reviewers') !== undefined],
    ['forge', forgeRecordComplete({ provider: at(config, 'git', 'forge_provider'), repo: at(config, 'git', 'forge_repo'),
      host: at(config, 'git', 'forge_host') })],
    ['surfaces', answeredSurfaces(at(config, 'review', 'triggers', 'risk_surface', 'surfaces')).answered],
    ['git_identity', identified],
    // committing records git ignores fails at every records commit, so the two settings have to agree before any step runs
    ['records', at(config, 'planning', 'commit_docs') === false || !recordsIgnored],
    // the testing policy is the project's policy file alone
    ['testing', isAcceptedTestScope(at(merged.layers.repo, 'testing', 'scope'))],
  ];
  return questions.filter(([, answered]) => !answered).map(([name]) => name);
}

export function setupRecords(dir, config, paths = [], archive = []) {
  const root = dirname(resolve(dir));
  const agile = agileDir(dir);
  const names = [statePath(dir), recordsPath(dir, '.gitignore'), backlogFile(agile), requirementsFile(agile),
    epicFile(agile, 'E-01'), storyRecord(agile, 'ST-1'), sprintFile(agile, 1), ...paths];
  // A tracked file can still sit under a rule that will hide the next record.
  const records = new Set(names.map((p) => relative(root, resolve(p)).split('\\').join('/')));
  const result = spawnSync('git', ['check-ignore', '--no-index', '-z', '--stdin'], {
    cwd: root, timeout: 10000, encoding: 'utf8', input: [...records, ...archive].join('\0') + '\0',
  });
  const ignored = (result.stdout || '').split('\0').filter(Boolean);
  const checked = result.status === 0 || result.status === 1;
  return { ignored, commit: checked && config.planning?.commit_docs !== false && !ignored.some((p) => records.has(p)) };
}

// `stored` is what the project's own settings hold, which never has the testing policy in it: that lives in its own file
export function setupFiles(dir, { config, layers, stored, warnings }, save) {
  const root = dirname(resolve(dir));
  const git = (...args) => boundedRun('git', args, { cwd: root, timeout: 10000 }).stdout.trim();
  const current = git('symbolic-ref', '--quiet', '--short', 'HEAD');
  const candidates = git('for-each-ref', '--format=%(refname:strip=2)', 'refs/heads').split('\n');
  const remote = git('symbolic-ref', '--quiet', '--short', 'refs/remotes/origin/HEAD').replace(/^origin\//, '');
  const protectedNames = resolveProtectedBranches(config.git);
  const base = [config.git?.base_branch, remote, ...protectedNames, current]
    .find((name) => isBranchName(name) && (candidates.includes(name) || (name === current && !candidates[0]))) || null;
  const paths = [];
  const file = join(dir, 'config.json');
  if (save && !base) throw new Error('no local base branch found, initialize git or check out the project base first');
  if (save && base && stored?.git?.base_branch !== base) {
    if (warnings.length || (stored?.git != null && !isPlainObject(stored.git))) {
      throw new Error(`repair the config before saving the base branch: ${warnings.join(', ') || file}`);
    }
    /** @param {any} layer the project's own settings, as they are */
    const withBase = (layer) => {
      const next = { ...layer, git: { ...layer?.git, base_branch: base } };
      if (config.git?.protected_branches === undefined && base !== protectedNames[0]) {
        next.git.protected_branches = [base, ...protectedNames.filter((name) => name !== base)];
      }
      return next;
    };
    // saved where the project's settings are: its section of the user's config, or the old file while it has no section
    const saved = saveProjectSettings(file, (layer) => (layer?.git?.base_branch === base ? null : withBase(layer)));
    if (saved.ok === false) throw new Error(`${saved.detail}; ${saved.hint}`);
    if (saved.where === 'file') {
      makeDir(dir);
      atomicWrite(file, JSON.stringify(withBase(stored), null, 2) + '\n');
      paths.push(relative(root, resolve(file)));
    }
  }
  const policy_missing = isAcceptedTestScope(layers.repo?.testing?.scope)
    && !existsSync(join(root, '.github', 'cadence', 'coverage-policy.json'));
  return { base, paths, policy_missing };
}
