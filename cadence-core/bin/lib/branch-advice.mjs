// @ts-check
// branch-advice.mjs - what the next first commit should do about the integration branch, from git and the project's files
// the decision itself is branch-decision.mjs; this is the one place that gathers what it judges, so a start and every
// later commit can't be told different things
'use strict';

import { join } from 'node:path';
import { agileDir, releaseFile } from './agile-paths.mjs';
import { readReleaseFile } from './agile-read.mjs';
import { configuredNameProblem, decideBranch, integrationBranchName, milestoneVersion } from './branch-decision.mjs';
// degrades to "", which reads as not-on-a-base
import { readCurrentBranch } from './git-head.mjs';
// shared with the audit so the two can't drift apart
import { readTags } from './git-tags.mjs';
import { onAgilePath } from './project-homes.mjs';
import { resolveProtectedBranches } from './protected-branches.mjs';
// reads '' on failure
import { readText } from './seam-input.mjs';

/**
 * @param {string} dir the project root @param {any} git the merged `git` settings
 * @param {{branch?: string, releaseBranch?: string | null}} [given] `branch` overrides the current one, and `releaseBranch`
 *   is the answered `git.release_branch_name` (`answeredReleaseBranch`), the only name an agile project's branch takes
 */
export function adviseBranch(dir, git, { branch: branchOverride, releaseBranch = null } = {}) {
  const planning = join(dir, '.planning');
  const branch = branchOverride !== undefined ? branchOverride : readCurrentBranch(dir);
  const agile = onAgilePath(planning);
  // branches are required on the agile path: trunk and an auto_branch of off read as their defaults there, so nothing
  // answers `stay` for them; `auto` still applies
  const mode = agile ? 'milestone' : (git.integration_branch || 'milestone');
  const autoBranch = agile && git.auto_branch === 'off' ? 'ask' : (git.auto_branch || 'ask');
  // one coercion for protected_branches, or this advises a named branch unprotected while git-guard honors it
  const protectedBranches = resolveProtectedBranches(git);
  const release = agile ? readReleaseFile(readText(releaseFile(agileDir(planning)))) : null;
  // the start was told to commit this release here, so nothing after it asks; `kept` rides only this answer
  if (release?.commitHere && release.commitHere === branch) {
    return { action: 'stay', branch, mode, currentBranch: branch,
      reason: `commit-here: the start was told to commit this release on ${branch}`, kept: true };
  }
  // an old-path file left beside a release must not name its branch
  const projectText = agile ? '' : readText(join(planning, 'PROJECT.md'));
  const roadmapText = agile ? '' : readText(join(planning, 'ROADMAP.md'));
  // old path: the configured name wins, and one failing the grammar on read is a naming problem, never a `create` under it
  // agile: the release branch's name alone (D-07), so integration_branch_name and the release's title name nothing
  const configured = git.integration_branch_name;
  const nameProblem = agile ? undefined : configuredNameProblem(configured);
  const integrationName = agile ? releaseBranch : integrationBranchName(projectText, roadmapText, configured);
  const noName = agile ? 'no release is open yet - /cad-next asks for the next version and makes its branch' : undefined;
  // the guard reads the version itself, so it holds under any branch name
  const version = milestoneVersion(projectText, roadmapText);
  // the whole tag list, unranked: `decideBranch` only tests membership
  // `dir` is the project root, so it's both where the question is asked and the root the answer must belong to
  const d = decideBranch({ mode, autoBranch, currentBranch: branch, protectedBranches, integrationName, nameProblem,
    noName, version, publishedVersions: readTags(dir, dir) });
  return { action: d.action, branch: d.branch, mode, currentBranch: branch, reason: d.reason };
}
