// @ts-check
// branch-advice.mjs - what the next commit should do about the release branch: create it, ask, or stay
// branches are required on an agile project, so an auto_branch of off reads as ask there; anywhere else there is no
// release branch, and commits land where HEAD is
'use strict';

import { join } from 'node:path';
import { agileDir, releaseFile } from './agile-paths.mjs';
import { readReleaseFile } from './agile-read.mjs';
// degrades to "", which reads as not-on-a-base
import { readCurrentBranch } from './git-head.mjs';
import { onAgilePath } from './project-homes.mjs';
import { resolveProtectedBranches } from './protected-branches.mjs';
// reads '' on failure
import { readText } from './seam-input.mjs';

/**
 * @param {string} dir the project root @param {any} git the merged `git` settings
 * @param {{branch?: string, releaseBranch?: string | null}} [given] `branch` overrides the current one, and `releaseBranch`
 *   is the open branch from `answeredReleaseBranch`
 * @returns {{action: 'create' | 'ask' | 'stay', branch: string | null, currentBranch: string, reason: string, kept?: true, switch_refused?: string}}
 */
export function adviseBranch(dir, git, { branch: branchOverride, releaseBranch = null } = {}) {
  const planning = join(dir, '.planning');
  const branch = branchOverride !== undefined ? branchOverride : readCurrentBranch(dir);
  const stay = (/** @type {string} */ reason) => ({ action: /** @type {const} */ ('stay'), branch, currentBranch: branch, reason });
  if (!onAgilePath(planning)) return stay('no agile project here, so there is no release branch: commits land on this branch, under git.on_protected');
  const release = readReleaseFile(readText(releaseFile(agileDir(planning))));
  // the start was told to commit this release here, so nothing after it asks; `kept` rides only this answer
  if (release?.commitHere && release.commitHere === branch) {
    return { ...stay(`commit-here: the start was told to commit this release on ${branch}`), kept: true };
  }
  // one coercion for protected_branches, or this advises a named branch unprotected while git-guard honors it
  if (!resolveProtectedBranches(git).includes(branch)) return stay('already off the protected branch');
  // a null name must never become a `checkout -b <null>`, so it is always an ask
  if (releaseBranch === null) {
    return { action: 'ask', branch: null, currentBranch: branch,
      reason: 'no release is open yet - /cad-next asks for the next version and makes its branch, or stay on this branch / abort' };
  }
  const auto = git.auto_branch === 'auto';
  return { action: auto ? 'create' : 'ask', branch: releaseBranch, currentBranch: branch,
    switch_refused: 'Stop before staging or committing. Report the git error, keep the current changes and retry the switch once the cause is resolved.',
    reason: auto ? 'auto: make the release branch and move to it before the first commit' : 'ask: prompt once before making the release branch' };
}
