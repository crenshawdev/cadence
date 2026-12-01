// @ts-check
// agile-git.mjs - every git child the agile path runs, and nothing else; it reads and writes no record (D-21)
// no call here checks out a branch: HEAD is where it was when the call came in (D-14)
'use strict';

import { isBranchName } from './config-value.mjs';
import { boundedRun } from './bounded-run.mjs';

const CHILD_TIMEOUT_MS = 10000;

// a loser of the create race reads the winner's branch on its next look, so a few looks is the whole retry
const CREATE_LOOKS = 5;
const LOOK_PAUSE_MS = 20;

/** @param {string} root @param {string[]} args */
const git = (root, args) => boundedRun('git', args, { cwd: root, timeout: CHILD_TIMEOUT_MS });

/** @typedef {{ok: false, reason: string, detail: string, hint: string}} GitRefusal */

/** @param {string} what */
const failed = (what) => /** @type {GitRefusal} */ ({ ok: false, reason: 'git-failed', detail: `git couldn't ${what}`,
  hint: 'run it at the top of the project, inside its repository, then re-run; nothing was written' });

/** Is `root` inside a git work tree? @param {string} root @returns {{ok: true} | GitRefusal} */
export function checkRepo(root) {
  const got = git(root, ['rev-parse', '--is-inside-work-tree']);
  if (got.ok && got.stdout.trim() === 'true') return { ok: true };
  return got.timedOut ? failed('answer in time')
    : { ok: false, reason: 'not-git', detail: `${root} is not inside a git repository`, hint: 'run it at the top of the project, inside its repository, then re-run; nothing was written' };
}

/** The branch HEAD is on, or null when HEAD is detached or git can't say. @param {string} root @returns {string | null} */
export function headBranch(root) {
  const got = git(root, ['symbolic-ref', '--short', '-q', 'HEAD']);
  return got.ok && got.stdout.trim() !== '' ? got.stdout.trim() : null;
}

/**
 * The commit a local branch points at, null when there is no such branch. Resolved as refs/heads/<name>, since a bare name also matches a tag.
 * @param {string} root @param {string} name @returns {{ok: true, sha: string | null} | GitRefusal}
 */
export function readBranch(root, name) {
  if (!isBranchName(name)) return failed(`read ${JSON.stringify(name)}, which is not a branch name`);
  const full = `refs/heads/${name}`;
  const got = git(root, ['for-each-ref', '--format=%(refname) %(objectname)', full]);
  if (!got.ok) return failed(`list the branch ${name}`);
  const line = got.stdout.split('\n').find((l) => l.startsWith(`${full} `));
  return { ok: true, sha: line ? line.slice(full.length + 1).trim() : null };
}

/**
 * Makes a local branch at a commit without checking it out, and says whether this call made it. A call that loses the race to create reads
 * the winner's branch as there; `sha` is the commit the branch holds afterward.
 * @param {string} root @param {string} name @param {string} at @returns {{ok: true, created: boolean, sha: string} | GitRefusal}
 */
export function makeBranch(root, name, at) {
  for (let look = 0; look < CREATE_LOOKS; look++) {
    const had = readBranch(root, name);
    if (had.ok === false) return had;
    if (had.sha !== null) return { ok: true, created: false, sha: had.sha };
    if (git(root, ['branch', '--no-track', name, at]).ok) return { ok: true, created: true, sha: at };
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, LOOK_PAUSE_MS);
  }
  return failed(`make the branch ${name}`);
}

/**
 * The release branch: reused as it is when it exists, else made at the commit of `main` (the first protected branch) and never checked out.
 * @param {string} root @param {string} name the release branch @param {string | undefined} main the first protected branch, if any
 * @returns {{ok: true, created: boolean, from: string | null} | GitRefusal}
 */
export function ensureReleaseBranch(root, name, main) {
  const had = readBranch(root, name);
  if (had.ok === false) return had;
  if (had.sha !== null) return { ok: true, created: false, from: null };
  const noMain = (/** @type {string} */ detail) => /** @type {GitRefusal} */ ({ ok: false, reason: 'no-main', detail,
    hint: 'make main a local branch, or name the branch the release starts from first in git.protected_branches, then re-run; nothing was written' });
  if (main === undefined) return noMain(`git.protected_branches is empty, so there is no main to make ${name} from`);
  const base = isBranchName(main) ? readBranch(root, main) : { ok: /** @type {const} */ (true), sha: null };
  if (base.ok === false) return base;
  if (base.sha === null) return noMain(`the first entry of git.protected_branches, ${JSON.stringify(main)}, is not a local branch`);
  const made = makeBranch(root, name, base.sha);
  return made.ok === false ? made : { ok: true, created: made.created, from: main };
}
