// @ts-check
// agile-setup.mjs - which of a project's setup questions are still open, in the order a first /cad-agile run asks them
// pure: the merged layers and whether git names who commits come in, names go out; nothing is read or written here
'use strict';

import { isBranchName } from './config-value.mjs';
import { isAcceptedTestScope, isPlainObject } from './config-merge.mjs';
import { forgeRecordComplete } from './forge-decision.mjs';
import { answeredSurfaces } from './surface-scan.mjs';

/** @typedef {'reviewers' | 'forge' | 'surfaces' | 'release_branch' | 'git_identity' | 'testing'} SetupQuestion */

/** @param {any} root @param {string[]} path */
function at(root, ...path) {
  return path.reduce((v, key) => (isPlainObject(v) ? v[key] : undefined), root);
}

/**
 * The release branch's name: the repository layer's own value when it passes `isBranchName`, else null. The one reader
 * of it, so setup, the branch advice and the land all agree on what "answered" means.
 * @param {{layers: {repo: any}}} merged what `mergeLayers` answered
 * @returns {string | null}
 */
export function answeredReleaseBranch({ layers }) {
  const name = at(layers.repo, 'git', 'release_branch_name');
  return isBranchName(name) ? name : null;
}

/**
 * The questions no layer answers, in the order they're asked. Testing is last because an answered surface is one of the
 * places its policy tests harder. "Answered" is read off the config, never off a flag saying setup ran.
 * @param {{config: any, layers: {repo: any}}} merged what `mergeLayers` answered
 * @param {boolean} identified whether git can name who commits
 * @returns {SetupQuestion[]}
 */
export function openQuestions(merged, identified) {
  const { config } = merged;
  /** @type {[SetupQuestion, boolean][]} */
  const questions = [
    ['reviewers', at(config, 'review', 'reviewers') !== undefined],
    ['forge', forgeRecordComplete({ provider: at(config, 'git', 'forge_provider'), repo: at(config, 'git', 'forge_repo'),
      host: at(config, 'git', 'forge_host') })],
    ['surfaces', answeredSurfaces(at(config, 'review', 'triggers', 'risk_surface', 'surfaces')).answered],
    // repo_only, so only the repository's own layer answers it, which `answeredReleaseBranch` reads
    ['release_branch', answeredReleaseBranch(merged) !== null],
    ['git_identity', identified],
    // the testing policy is honoured from the repository layer alone
    ['testing', isAcceptedTestScope(at(merged.layers.repo, 'testing', 'scope'))],
  ];
  return questions.filter(([, answered]) => !answered).map(([name]) => name);
}
