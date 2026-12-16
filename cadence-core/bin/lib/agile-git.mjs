// @ts-check
// agile-git.mjs - every git child the agile path runs, and nothing else; it reads and writes no record (D-21)
// no call here checks out a branch: HEAD is where it was when the call came in (D-14)
'use strict';

import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { closeSync, constants, lstatSync, openSync, readdirSync, readFileSync, readlinkSync, realpathSync, writeSync } from 'node:fs';
import { dirname, isAbsolute, posix, relative, resolve, sep } from 'node:path';
import { releaseVersionOf } from './agile-setup.mjs';
import { isBranchName } from './config-value.mjs';
import { boundedRun } from './bounded-run.mjs';
import { readCurrentBranch } from './git-head.mjs';
import { appendFile, atomicWrite, makeDir, unlinkFile, withPlanningFileLock } from './planning-store.mjs';
import { suiteBounds } from './test-seam.mjs';
import { sleep } from './text-util.mjs';

const CHILD_TIMEOUT_MS = 10000;

// a merge touches the working tree, and a child killed halfway leaves it half done, so it gets longer than a ref read does
const MERGE_TIMEOUT_MS = 60000;
// a path list can run past Node's 1 MiB default
const LIST_BYTES = 64 * 1024 * 1024;

// a loser of the create race reads the winner's branch on its next look, so a few looks is the whole retry
const CREATE_LOOKS = 5;
const LOOK_PAUSE_MS = 20;

/** @param {string} root @param {string[]} args */
const git = (root, args) => boundedRun('git', args, { cwd: root, timeout: CHILD_TIMEOUT_MS });

const RELEASE_KEY = 'cadence.releaseBranch';

// Local Git config is shared by all worktrees of the same repository.
export function releaseLayers(root, layers) {
  const local = git(root, ['config', '--local', '--get', RELEASE_KEY]);
  let name = local.stdout.trimEnd();
  if (!isBranchName(name)) {
    if (isBranchName(layers.repo?.git?.release_branch_name)) return layers;
    const refs = git(root, ['for-each-ref', '--format=%(refname:strip=2)', 'refs/heads/release/v*']);
    const open = refs.stdout.split('\n').filter((branch) => {
      const version = releaseVersionOf(branch);
      if (!version) return false;
      const tag = readTag(root, version);
      return tag.ok && !tag.exists;
    });
    if (open.length !== 1) return layers;
    [name] = open;
  }
  return { ...layers, repo: { ...layers.repo, git: { ...layers.repo?.git, release_branch_name: name } } };
}

/** @returns {{ok: true} | GitRefusal} */
export function setReleaseBranch(root, name) {
  const previous = git(root, ['config', '--local', '--get', RELEASE_KEY]);
  if (name === (previous.ok ? previous.stdout.trimEnd() : null)) return { ok: true };
  const args = name === null ? ['--unset-all', RELEASE_KEY] : ['--replace-all', RELEASE_KEY, name];
  const result = gitWrite(root, ['config', '--local', ...args]);
  return result.ok ? { ok: true } : failed(`update ${RELEASE_KEY} in local Git config. ${result.stderr}`);
}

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

/** The repository's common git folder, absolute, shared by all its worktrees. @param {string} root @returns {{ok: true, dir: string} | GitRefusal} */
export function commonGitDir(root) {
  const got = git(root, ['rev-parse', '--git-common-dir']);
  const dir = got.ok ? got.stdout.replace(/\n$/, '') : '';
  // git answers relative to where it ran when the common folder is the one under it
  return dir ? { ok: true, dir: resolve(root, dir) } : failed(got.timedOut ? 'answer in time' : 'find the repository');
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
 * Whether the name is taken as a tag, local refs only: a tag by that name, or one under it as a child ref (`1.0.0/rc1`), since git can't make a ref that is a directory of another. The name is the caller's
 * to have checked as a version git takes as a tag, so it holds no pattern character.
 * @param {string} root @param {string} name @returns {{ok: true, exists: boolean} | GitRefusal}
 */
export function readTag(root, name) {
  const full = `refs/tags/${name}`;
  const got = git(root, ['for-each-ref', '--format=%(refname)', full]);
  if (!got.ok) return failed(`list the tag ${name}`);
  return { ok: true, exists: got.stdout.split('\n').some((ref) => ref === full || ref.startsWith(`${full}/`)) };
}

/**
 * A file's text as a commit holds it, read through git with nothing checked out; null when the commit has no file at that path. The path is read from the project's
 * folder, as `ensureReleaseBranch` reads `<rev>:./<path>`, so a project below the repository's top finds its own files.
 * @param {string} root @param {string} sha @param {string} rel the path from the project's folder @returns {{ok: true, text: string | null} | GitRefusal}
 */
export function readFileAt(root, sha, rel) {
  const got = git(root, ['cat-file', 'blob', `${sha}:./${rel}`]);
  if (got.timedOut) return failed('answer in time');
  return { ok: true, text: got.ok ? got.stdout : null };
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
    sleep(LOOK_PAUSE_MS);
  }
  return failed(`make the branch ${name}`);
}

/**
 * The first of `records` (paths from `root`) that HEAD tracks and the commit `rev` doesn't, null when `rev` holds every one HEAD does.
 * @param {string} root @param {string} rev @param {string[] | undefined} records @returns {{ok: true, path: string | null} | GitRefusal}
 */
function recordsLacking(root, rev, records) {
  for (const path of records || []) {
    const [here, there] = ['HEAD', rev].map((r) => git(root, ['cat-file', '-e', `${r}:./${path}`]));
    if (here.timedOut || there.timedOut) return failed('answer in time');
    if (here.ok && !there.ok) return { ok: true, path };
  }
  return { ok: true, path: null };
}

/**
 * The release branch: reused as it is when it exists (never moved, but refused when it lacks a record HEAD tracks), else made at the commit of `main` (the first protected branch) and never checked out.
 * A new one is refused when HEAD tracks one of `records` (paths from `root`: the agile folder and the project's state file) and main doesn't: the
 * switch onto it would take that path away, and the step call after it would say the project isn't on the agile path.
 * @param {string} root @param {string} name the release branch @param {string | undefined} main the first protected branch, if any @param {string[]} [records]
 * @returns {{ok: true, created: boolean, from: string | null} | GitRefusal}
 */
export function ensureReleaseBranch(root, name, main, records) {
  const had = readBranch(root, name);
  if (had.ok === false) return had;
  if (had.sha !== null) {
    const lacks = recordsLacking(root, had.sha, records);
    if (lacks.ok === false) return lacks;
    if (lacks.path !== null) {
      return { ok: false, reason: 'setup-not-on-branch', detail: `${lacks.path} is tracked here but not on ${name}, so ${name} doesn't hold the agile records`,
        hint: `merge the agile setup into ${name}, then re-run; nothing was made or moved` };
    }
    return { ok: true, created: false, from: null };
  }
  const base = readMain(root, main, `make ${name} from`);
  if (base.ok === false) return base;
  const lacks = recordsLacking(root, base.sha, records);
  if (lacks.ok === false) return lacks;
  if (lacks.path !== null) {
    return { ok: false, reason: 'setup-not-on-main', detail: `${lacks.path} is tracked here but not on ${main}, so ${name} made from ${main} would have no agile records`,
      hint: `merge the agile setup into ${main}, then re-run; nothing was made` };
  }
  const made = makeBranch(root, name, base.sha);
  return made.ok === false ? made : { ok: true, created: made.created, from: main };
}

/**
 * The configured base branch for a release, or the first protected branch by default.
 * @param {string} root @param {string | undefined} main the first protected branch, if any @param {string} use what the commit is wanted for, finishing "there is no main to ..."
 * @returns {{ok: true, sha: string} | GitRefusal}
 */
export function readMain(root, main, use) {
  const noMain = (/** @type {string} */ detail) => /** @type {GitRefusal} */ ({ ok: false, reason: 'no-main', detail,
    hint: 'make main a local branch, or name the branch the release starts from first in git.protected_branches, then re-run; nothing was written' });
  if (main === undefined) return noMain(`git.protected_branches is empty, so there is no main to ${use}`);
  const base = isBranchName(main) ? readBranch(root, main) : { ok: /** @type {const} */ (true), sha: null };
  if (base.ok === false) return base;
  if (base.sha === null) return noMain(`the first entry of git.protected_branches, ${JSON.stringify(main)}, is not a local branch`);
  return { ok: true, sha: base.sha };
}

/**
 * Is a fix branch's work already in main's commit `at`: its tip is an ancestor of `at`, and not a commit on main's own line, so the commits came in through a merge.
 * A branch with no commit of its own sits on main's line (it was made there), and so does one main took by a fast-forward, which can't be told from it; both read as not held.
 * @param {string} root @param {string} tip @param {string} at @returns {boolean}
 */
function heldByMain(root, tip, at) {
  if (!git(root, ['merge-base', '--is-ancestor', tip, at]).ok) return false;
  const line = merging(root, ['rev-list', '--first-parent', at]);
  return line.ok && !line.stdout.split('\n').includes(tip);
}

/**
 * A fix's branch at a commit, without checking it out. A fix's branch is new every time: one already there is refused, never reused or moved.
 * @param {string} root @param {string} name @param {string} at @returns {{ok: true} | GitRefusal}
 */
export function makeFixBranch(root, name, at) {
  const taken = (/** @type {string} */ sha) => /** @type {GitRefusal} */ ({ ok: false, reason: 'branch-taken', detail: `the branch ${name} is already there, at ${sha.slice(0, 10)}`,
    hint: heldByMain(root, sha, at)
      ? `the fix's commits are on main already: run agile.mjs pull-in with HEAD on the release branch to bring them into it, delete the branch ${name} after, then re-run; nothing was made`
      : `finish that fix, or give the task another name, then re-run; nothing was made` });
  const had = readBranch(root, name);
  if (had.ok === false) return had;
  if (had.sha !== null) return taken(had.sha);
  if (git(root, ['branch', '--no-track', name, at]).ok) return { ok: true };
  // a call that lost the race to make it reads the winner's branch and refuses it like any other
  const now = readBranch(root, name);
  if (now.ok === false) return now;
  return now.sha === null ? failed(`make the branch ${name}`) : taken(now.sha);
}

/** @typedef {{ok: true, merged: boolean, commit: string | null, open?: boolean, files?: string[]} | GitRefusal | (GitRefusal & {files: string[]})} MergeAnswer */

/** @param {string} root @param {string[]} args @returns {{ok: boolean, stdout: string, timedOut: boolean}} */
const merging = (root, args) => boundedRun('git', args, { cwd: root, timeout: MERGE_TIMEOUT_MS, maxBuffer: LIST_BYTES });

function gitWrite(root, args) {
  const got = spawnSync('git', args, { cwd: root, timeout: MERGE_TIMEOUT_MS, killSignal: 'SIGKILL', encoding: 'utf8', maxBuffer: LIST_BYTES, stdio: ['ignore', 'pipe', 'pipe'] });
  return { ok: got.status === 0, stdout: got.stdout ?? '', timedOut: got.signal === 'SIGKILL', stderr: (got.stderr || got.error?.message || '').trim() };
}

/** A git failure of a merge, said as one: the run could not be completed, which is never a collision. @param {string} what @param {boolean} timedOut */
const mergeFailed = (what, timedOut) => /** @type {GitRefusal} */ ({ ok: false, reason: 'git-failed',
  detail: `git couldn't ${what}${timedOut ? ' in time' : ''}`,
  hint: 'look at the repository with git status; if a merge is in progress, git merge --abort puts it back; then re-run' });

/** The commit MERGE_HEAD names, or null when no merge is in progress. @param {string} root @returns {string | null} */
function openMerge(root) {
  const got = git(root, ['rev-parse', '-q', '--verify', 'MERGE_HEAD']);
  return got.ok ? got.stdout.trim() : null;
}

/** Puts back this call's own trial merge, and says so when it could not. A merge of another commit is someone else's, and is left alone. @param {string} root @param {string} sha @returns {boolean} */
function abortMerge(root, sha) {
  const open = openMerge(root);
  return open === null || (open === sha && merging(root, ['merge', '--abort']).ok);
}

/**
 * Where the project's folder sits in its repository: the repository's top folder, and the project's path from there with its trailing slash ('' at the top).
 * Git prints paths from the top and reads a bare `<rev>:<path>` from the top, while every caller names paths from the project's folder.
 * @param {string} root @returns {{ok: true, top: string, prefix: string} | GitRefusal}
 */
function place(root) {
  // one call each, and only the final line feed is git's: a name may hold a line feed or start with a space
  const got = git(root, ['rev-parse', '--show-toplevel']);
  const pre = got.ok ? git(root, ['rev-parse', '--show-prefix']) : got;
  const top = got.ok ? got.stdout.replace(/\n$/, '') : '';
  if (!top || !pre.ok) return failed(got.timedOut || pre.timedOut ? 'answer in time' : 'find the project inside its repository');
  return { ok: true, top, prefix: pre.stdout.replace(/\n$/, '') };
}

/**
 * The paths an ignored file would be lost under: every path the incoming side added or changed since the merge base, and any leading part of one
 * that an ignored file holds where the merge needs a folder. Git treats an ignored file as expendable: a trial merge would overwrite it, and the
 * abort would then remove the path with the bytes gone. The trial runs with directory renames off (see mergeInto), so a file lands where the
 * incoming side put it. A file/directory conflict moves a file to `<path>~HEAD` or `<path>~<commit>` (and a `_0`, `_1`... after it when that name is taken, with no bound), and git's merge
 * overwrites an ignored file there too, with or without --no-overwrite-ignore, so every name that begins that way is guarded for every path and every folder above one. A history with more than one best
 * common ancestor merges on a virtual base, so a path is guarded when it differs from any of them. A name that isn't UTF-8 can't be read back from git's text, so it is refused.
 * @param {string} root @param {string} sha @returns {{ok: true, paths: string[], sub: boolean} | GitRefusal}
 */
function ignoredInTheWay(root, sha) {
  const base = merging(root, ['merge-base', '--all', 'HEAD', sha]);
  if (!base.ok || base.stdout.trim() === '') return mergeFailed('find the commit HEAD and the incoming commit share', base.timedOut);
  const wanted = new Set();
  for (const b of lines(base.stdout)) {
    // --no-relative: a user's diff.relative would print these from the project's folder, and they are read from the top
    const added = merging(root, ['diff', '--name-only', '--no-relative', '--no-renames', '--diff-filter=d', '-z', b, sha, '--']);
    if (!added.ok) return mergeFailed('list what the merge would write', added.timedOut);
    for (const p of added.stdout.split('\0')) if (p !== '') wanted.add(p);
  }
  return ignoredAmong(root, [...wanted], false, ['HEAD', sha]);
}


/**
 * Which of the paths a merge or a pick would write hold an ignored file, or a leading part of one does. See ignoredInTheWay for why. A pick
 * asks for `untracked` too: its commits run in one git call, and an earlier one that ignores a path makes git treat an untracked file there as
 * expendable for the next, so the file is guarded from the start, and so is one inside a folder where a pick writes a file. A path the incoming side adds as a file
 * where the working tree has a folder holding an ignored file is guarded too: git lists the leaf under it, which is neither the path nor a folder above it.
 * `wanted` is as git prints it, from the repository's top: each is looked up there, git's status is asked about it there, and what it prints is compared there. The paths
 * answered are from the project's folder (`../` for one above it), and `sub` says the project is below the top, so a refusal can say which paths it names.
 * `labels` are the names git gives the two sides of a conflict (`HEAD`, and the incoming commit, or for a pick the start of its ID): a name that begins `<path>~<label>`, for the path and every folder above it, is guarded too.
 * @param {string} root @param {string[]} wanted @param {boolean} [untracked] @param {string[]} [labels] @returns {{ok: true, paths: string[], sub: boolean} | GitRefusal}
 */
function ignoredAmong(root, wanted, untracked = false, labels = []) {
  const odd = wanted.find((p) => p.includes('\uFFFD'));
  if (odd !== undefined) {
    return /** @type {GitRefusal} */ ({ ok: false, reason: 'unreadable-path', detail: `the incoming commit tracks a path whose name isn't UTF-8 (${JSON.stringify(odd)}), so the merge can't check what it would overwrite`,
      hint: 'rename that file on its branch, then re-run; nothing was merged' });
  }
  const at = place(root);
  if (at.ok === false) return at;
  const { top, prefix } = at;
  // a volume that folds case finds Build.cache for build.cache, and git's pathspec doesn't, so each name is looked up as the volume holds it
  const folds = git(root, ['config', '--type=bool', '--get', 'core.ignorecase']);
  const fold = folds.ok && folds.stdout.trim() === 'true';
  const folders = new Set(labels.length ? wanted.flatMap((p) => p.split('/').map((_, n, parts) => parts.slice(0, n + 1).join('/'))) : []);
  const moved = [...folders].flatMap((q) => conflictNames(top, q, labels, fold));
  const there = [...new Set([...wanted, ...moved].flatMap((p) => occupants(top, p, fold)))];
  const found = [];
  for (let i = 0; i < there.length; i += 200) {
    const chunk = there.slice(i, i + 200);
    // status exits 0 whatever it finds, so a failure can't pass for "nothing ignored"; an ignored folder is listed as itself with a trailing slash
    const seen = merging(top, ['--literal-pathspecs', 'status', '--porcelain', '-z', '--ignored=matching', '--untracked-files=all', '--', ...chunk]);
    if (!seen.ok) return mergeFailed('read which files the working tree ignores', seen.timedOut);
    const ignored = seen.stdout.split('\0').filter((entry) => entry.startsWith('!! ')).map((entry) => entry.slice(3));
    const loose = untracked ? seen.stdout.split('\0').filter((entry) => entry.startsWith('?? ')).map((entry) => entry.slice(3)) : [];
    for (const q of chunk) if (ignored.some((i) => i.replace(/\/$/, '') === q || (i.endsWith('/') && q.startsWith(i)) || i.startsWith(`${q}/`)) || loose.some((u) => u === q || u.startsWith(`${q}/`))) found.push(q);
  }
  return { ok: true, paths: prefix === '' ? found : found.map((q) => posix.relative(prefix.replace(/\/$/, ''), q)), sub: prefix !== '' };
}

/**
 * The names the working tree holds beside `q` that begin `<q's name>~<label>`: where a file/directory conflict moves a file, whatever its counter has reached. With `fold`, case is not compared.
 * @param {string} root @param {string} q @param {string[]} labels @param {boolean} fold
 */
function conflictNames(root, q, labels, fold) {
  const at = q.lastIndexOf('/');
  const [parent, name] = at < 0 ? ['', q] : [q.slice(0, at), q.slice(at + 1)];
  const same = (/** @type {string} */ n) => (fold ? n.toLowerCase() : n);
  /** @type {string[]} */
  let names;
  try { names = readdirSync(parent === '' ? root : `${root}/${parent}`); } catch { return []; }
  return names.filter((n) => labels.some((l) => same(n).startsWith(same(`${name}~${l}`)))).map((n) => (parent === '' ? n : `${parent}/${n}`));
}

/**
 * What the working tree holds at `p` or at a leading part of it: the path itself, or the first part that isn't a folder, where the merge needs one.
 * With `fold`, each part is the spelling the folder holds when it differs from `p`'s only in case, so the answer names the file that is there.
 * @param {string} root @param {string} p @param {boolean} [fold]
 */
function occupants(root, p, fold = false) {
  const parts = p.split('/');
  /** @type {string[]} */ const held = [];
  for (let n = 1; n <= parts.length; n++) {
    if (fold) parts[n - 1] = heldAs(`${root}/${parts.slice(0, n - 1).join('/')}`, parts[n - 1]);
    const q = parts.slice(0, n).join('/');
    const at = lstatOrNull(`${root}/${q}`);
    if (at === null) break;
    if (n === parts.length || !at.isDirectory()) held.push(q);
    if (!at.isDirectory()) break;
  }
  return held;
}

/** The name `dir` holds that is `name` or differs from it only in case, else `name`. @param {string} dir @param {string} name */
function heldAs(dir, name) {
  try {
    const names = readdirSync(dir);
    return names.includes(name) ? name : names.find((n) => n.toLowerCase() === name.toLowerCase()) ?? name;
  } catch { return name; }
}

/** @param {string} path */
function lstatOrNull(path) {
  try { return lstatSync(path); } catch { return null; }
}

/**
 * The merge commit HEAD is, when its parents are the tip the merge started from and the commit merged; else null. The one proof a merge landed
 * on the branch the call checked, however its commit ended.
 * @param {string} root @param {string} tip @param {string} sha @returns {string | null}
 */
function landed(root, tip, sha) {
  const got = git(root, ['rev-list', '--parents', '--max-count=1', 'HEAD']);
  const [head, first, second] = got.ok ? got.stdout.trim().split(' ') : [];
  return head && first === tip && second === sha ? head : null;
}

/**
 * Merges one commit into the branch HEAD is on, as a merge commit and never a fast-forward, so each landing shows as one commit. The caller
 * resolves a branch to its commit once and hands it here with the branch's name; the merge never reads the ref again. A collision aborts
 * the trial and answers the conflicted files, with HEAD, the index and the working tree as they were. Nothing here checks out a branch (D-14).
 * One merge runs at a time per repository: a second call waits, then refuses.
 * A caller that worked some files out itself hands them in `settled`, each a path from `root` with its whole text, with `at`, the commit of `into` they were worked
 * out against. The merge writes each over whatever git made of that path and stages it, and a collision in those paths alone is no collision. This file judges
 * none of the texts (D-21). A merge whose HEAD isn't at `at` is refused with nothing merged, `files` empty or not.
 * With `open`, a collision in files that aren't settled leaves the merge open, the settled texts staged and the rest as git left them, and answers those files (D-37).
 * @param {string} root @param {{into: string, sha: string, name: string, open?: boolean, subject?: string, intoAt?: string, settled?: {at: string, files: {path: string, text: string}[]}}} what the branch HEAD must be on, the commit to merge, that commit's branch name; `subject` replaces the commit's `Merge <name> into <into>` for a caller whose merge says more (a release names its version); `intoAt` is the commit of `into` the caller judged the merge against, and the merge is refused when HEAD is no longer there
 * @returns {MergeAnswer}
 */
export function mergeInto(root, what) {
  return underMergeLock(root, () => mergeLocked(root, what), 'merged');
}


function underMergeLock(root, fn, did) {
  const dir = git(root, ['rev-parse', '--absolute-git-dir']);
  if (!dir.ok || dir.stdout.trim() === '') return mergeFailed('find the repository', dir.timedOut);
  const held = withPlanningFileLock(`${dir.stdout.trim()}/cadence-merge`, fn, 'merge-locked');
  if (held.ok === false) {
    return { ok: false, reason: held.reason, detail: held.detail,
      hint: `another merge or pick in this repository is running; wait for it, or delete the lock file if its run died, then re-run; nothing was ${did}` };
  }
  return held.value;
}

/** @param {string} root @param {{into: string, sha: string, name: string, open?: boolean, subject?: string, intoAt?: string, settled?: {at: string, files: {path: string, text: string}[]}}} what @returns {MergeAnswer} */
function mergeLocked(root, { into, sha, name, settled, open, subject, intoAt }) {
  if (!/^[0-9a-f]{40,64}$/.test(sha)) return mergeFailed(`merge ${JSON.stringify(sha)}, which is not a commit id`, false);
  const on = readCurrentBranch(root);
  if (on !== into) {
    return { ok: false, reason: 'wrong-branch', detail: `HEAD is on ${on || 'no branch'}, and the merge goes into ${into}`,
      hint: `run git switch ${into}, then re-run; nothing was merged` };
  }
  const start = git(root, ['rev-parse', 'HEAD']);
  if (!start.ok) return mergeFailed(`read where ${into} is`, start.timedOut);
  const tip = start.stdout.trim();
  const unseen = merging(root, ['rev-list', '--max-count=1', sha, '^HEAD']);
  if (!unseen.ok) return mergeFailed(`tell whether ${name} is already in ${into}`, unseen.timedOut);
  if (unseen.stdout.trim() === '') return { ok: true, merged: false, commit: null };
  if (intoAt !== undefined && intoAt !== tip) {
    return { ok: false, reason: 'main-moved', detail: `${into} is at ${tip.slice(0, 10)}, and what the merge would change was judged against ${intoAt.slice(0, 10)}`,
      hint: 'run the call again, which judges it again; nothing was merged' };
  }
  if (settled && settled.at !== tip) {
    return { ok: false, reason: 'release-moved', detail: `${into} is at ${tip.slice(0, 10)}, and the files were worked out against ${settled.at.slice(0, 10)}`,
      hint: 'run the call again, which works them out again; nothing was merged' };
  }
  const settledPaths = settled ? settled.files.map((f) => f.path) : [];
  const outside = settledPaths.find((p) => p === '' || isAbsolute(p) || p.split('/').includes('..'));
  if (outside !== undefined) return mergeFailed(`write ${JSON.stringify(outside)}, which is not a path inside the repository`, false);

  if (openMerge(root) !== null) {
    return { ok: false, reason: 'merge-open', detail: 'a merge is already in progress in this repository', hint: 'finish it or run git merge --abort, then re-run; nothing was merged' };
  }
  const dirty = merging(root, ['status', '--porcelain', '--untracked-files=no']);
  if (!dirty.ok) return mergeFailed('read the working tree', dirty.timedOut);
  if (dirty.stdout.trim() !== '') {
    return { ok: false, reason: 'dirty-tree', detail: `tracked files have uncommitted changes, and a merge that stops can't put them back:\n${dirty.stdout.trimEnd()}`,
      hint: 'commit or stash them, then re-run; nothing was merged' };
  }
  const way = ignoredInTheWay(root, sha);
  if (way.ok === false) return way;
  if (way.paths.length) {
    return { ok: false, reason: 'ignored-in-the-way', detail: `a merge of ${name} would write over ${way.paths.join(', ')}, where this working tree holds an ignored file${way.sub ? ' (paths from the project\'s folder)' : ''}`,
      hint: 'move or keep that file somewhere else, then re-run; nothing was merged' };
  }

  // the branch's own mergeOptions are emptied, so a -s or -X there can't change what merges; directory renames are off so a file lands where the guard looked
  /** @type {string[]} */
  let left = [];
  const trial = merging(root, ['-c', `branch.${into}.mergeOptions=`, '-c', 'merge.directoryRenames=false', 'merge', '--no-ff', '--no-commit', sha]);
  if (!trial.ok) {
    // a conflict leaves this commit's merge open with unmerged paths; anything else - an untracked file in the way, a killed child - is not one
    const mine = openMerge(root) === sha;
    const listed = mine ? merging(root, ['diff', '--name-only', '--no-relative', '--diff-filter=U', '-z']) : null;
    const at = mine ? place(root) : null;
    // git prints these from the repository's top, and the settled paths are from the project's folder
    const unmerged = listed?.ok && at?.ok ? listed.stdout.split('\0').filter((p) => p !== '').map((p) => (at.prefix === '' ? p : posix.relative(at.prefix.replace(/\/$/, ''), p))) : [];
    const files = unmerged.filter((p) => !settledPaths.includes(p));
    // a collision in files the caller settled alone goes on: their texts are written over what git left
    if (!(mine && unmerged.length && (files.length === 0 || open))) {
      const aborted = abortMerge(root, sha);
      if (!aborted) return mergeFailed(`abort the merge of ${name}`, trial.timedOut);
      if (mine && files.length) {
        return { ok: false, reason: 'collision', files, detail: `${name} and ${into} changed the same lines: ${files.join(', ')}`,
          hint: 'fix the collision on a branch of its own, or have an agent fix it and go through the diff review; nothing was merged' };
      }
      return mergeFailed(`merge ${name} into ${into}`, trial.timedOut);
    }
    left = files;
  }
  const put = settled ? putSettled(root, settled.files) : /** @type {{ok: true}} */ ({ ok: true });
  if (put.ok === false) {
    const back = abortMerge(root, sha);
    // the abort keeps a file that differs between the index and the working tree, so a settled file a failed stage left written is taken back from HEAD
    for (const f of settled?.files ?? []) if (git(root, ['cat-file', '-e', `HEAD:./${f.path}`]).ok) merging(root, ['--literal-pathspecs', 'checkout', '-q', 'HEAD', '--', f.path]);
    return mergeFailed(`write ${put.what}${back ? `, so the merge of ${name} was put back` : `, or abort the merge of ${name}`}`, false);
  }
  if (left.length) return { ok: true, merged: false, commit: null, open: true, files: left };
  const message = subject ?? `Merge ${name} into ${into}`;
  // a caller that judged the merge against `intoAt` gets a commit made onto that commit and nowhere else: the ref moves only from it, so a branch that moved since is no merge's
  /** @type {{ok: boolean, stdout: string, timedOut: boolean, stderr?: string, refused?: GitRefusal}} */
  const made = intoAt === undefined ? gitWrite(root, ['commit', '--no-edit', '-m', message]) : commitOnto(root, tip, sha, message);
  // a commit killed after it moved the branch (a slow post-commit hook) still landed: HEAD's parents say so, whatever the child answered
  const commit = landed(root, tip, sha);
  if (commit !== null) return { ok: true, merged: true, commit };
  // a hook refused: no commit was made, so the trial is put back and the ref is where it was
  if (made.refused) return abortMerge(root, sha) ? made.refused : mergeFailed(`abort the merge of ${name}, after a hook refused it`, false);
  if (intoAt !== undefined && !made.ok) {
    const now = git(root, ['rev-parse', 'HEAD']);
    if (now.ok && now.stdout.trim() !== tip) {
      if (!abortMerge(root, sha)) return mergeFailed(`abort the merge of ${name}, after ${into} moved from ${tip.slice(0, 10)}`, false);
      return { ok: false, reason: 'main-moved', detail: `${into} moved from ${tip.slice(0, 10)} to ${now.stdout.trim().slice(0, 10)} while the merge was made, and what it would change was judged against ${intoAt.slice(0, 10)}`,
        hint: 'run the call again, which judges it again; nothing was merged' };
    }
  }
  if (made.ok) return mergeFailed(`confirm the merge of ${name} landed on ${into}, which HEAD is no longer on`, false);
  const fault = abortMerge(root, sha) ? mergeFailed(`commit the merge of ${name}`, made.timedOut) : mergeFailed(`commit the merge of ${name}, or abort it`, made.timedOut);
  if (made.stderr) fault.detail += `\n${made.stderr}`;
  return fault;
}

/**
 * The hooks a `git merge` commit runs before it is made, in its order and honouring `core.hooksPath` (`git hook run` does): pre-merge-commit, prepare-commit-msg, commit-msg, the last two
 * on a message file in the git dir that either may rewrite. The first one to fail refuses, by name. Answers the message as the hooks left it.
 * @param {string} root @param {string} message @returns {{ok: true, file: string} | GitRefusal}
 */
function hooksBefore(root, message) {
  const dir = git(root, ['rev-parse', '--absolute-git-dir']);
  const at = place(root);
  if (!dir.ok || dir.stdout.trim() === '' || at.ok === false) return failed('find the repository');
  const gitDir = dir.stdout.trim();
  const file = `${gitDir}/COMMIT_EDITMSG`;
  try { atomicWrite(file, `${message}\n`); } catch { return failed('write the commit message'); }
  for (const [hook, args] of /** @type {[string, string[]][]} */ ([['pre-merge-commit', []], ['prepare-commit-msg', [file, 'merge']], ['commit-msg', [file]]])) {
    const ran = runHook(at.top, gitDir, hook, args);
    if (ran.ok) continue;
    return { ok: false, reason: 'hook-refused', detail: `the ${hook} hook ${ran.timedOut ? 'did not finish in time' : 'refused the merge commit'}${ran.out ? `:\n${ran.out}` : ''}`,
      hint: `fix what the ${hook} hook objects to, or the hook, then re-run; nothing was merged` };
  }
  return { ok: true, file };
}

/**
 * One hook of the repository, run as git runs it for a commit: from the work tree's top, with the index it commits. A hook that isn't there passes.
 * @param {string} top @param {string} gitDir @param {string} hook @param {string[]} args @returns {{ok: boolean, timedOut: boolean, out: string}}
 */
function runHook(top, gitDir, hook, args) {
  const got = spawnSync('git', ['hook', 'run', '--ignore-missing', hook, ...(args.length ? ['--', ...args] : [])],
    { cwd: top, env: { ...process.env, GIT_INDEX_FILE: `${gitDir}/index` }, encoding: 'utf8', timeout: MERGE_TIMEOUT_MS, killSignal: 'SIGKILL', maxBuffer: LIST_BYTES, stdio: ['ignore', 'pipe', 'pipe'] });
  return { ok: got.status === 0, timedOut: got.signal === 'SIGKILL', out: `${got.stderr ?? ''}${got.stdout ?? ''}`.trim().slice(-1000) };
}

/**
 * The open trial merge's commit, made with `tip` and `sha` as its parents and the index's tree, and put on the branch HEAD is on only from `tip`: the ref moves from that value or not at all, so it can't
 * land on a commit the caller never saw. The index and the working tree are the commit's already, and the merge's own state is dropped, as `git commit` would. The hooks a merge commit runs run
 * around it (`hooksBefore`, then post-commit and post-merge once the ref has moved, whose failure changes nothing); one that refuses is answered in `refused`, with the ref where it was.
 * @param {string} root @param {string} tip @param {string} sha @param {string} message @returns {{ok: boolean, stdout: string, timedOut: boolean, stderr?: string, refused?: GitRefusal}}
 */
function commitOnto(root, tip, sha, message) {
  const hooked = hooksBefore(root, message);
  if (hooked.ok === false) return { ok: false, stdout: '', timedOut: false, refused: hooked };
  const tree = merging(root, ['write-tree']);
  if (!tree.ok) return tree;
  const signs = git(root, ['config', '--type=bool', '--get', 'commit.gpgsign']);
  const made = gitWrite(root, ['commit-tree', ...(signs.ok && signs.stdout.trim() === 'true' ? ['-S'] : []), tree.stdout.trim(), '-p', tip, '-p', sha, '-F', hooked.file]);
  if (!made.ok) return made;
  const moved = merging(root, ['update-ref', '-m', `commit (merge): ${message}`, 'HEAD', made.stdout.trim(), tip]);
  if (moved.ok) {
    merging(root, ['merge', '--quit']);
    const at = place(root);
    const dir = git(root, ['rev-parse', '--absolute-git-dir']);
    if (at.ok && dir.ok) for (const [hook, args] of /** @type {[string, string[]][]} */ ([['post-commit', []], ['post-merge', ['0']]])) runHook(at.top, dir.stdout.trim(), hook, args);
  }
  return moved;
}

/**
 * The settled files written into the open trial merge and staged, each over what git made of its path. A path that is, or sits under, a link is refused: the
 * write would leave the tree. @param {string} root @param {{path: string, text: string}[]} files @returns {{ok: true} | {ok: false, what: string}}
 */
function putSettled(root, files) {
  for (const f of files) {
    const at = resolve(root, f.path);
    try {
      makeDir(dirname(at));
      const home = realpathSync(root);
      const under = realpathSync(dirname(at));
      if (under !== home && !under.startsWith(`${home}${sep}`)) return { ok: false, what: f.path };
      if (lstatOrNull(at)?.isSymbolicLink()) return { ok: false, what: f.path };
      atomicWrite(at, f.text);
    } catch { return { ok: false, what: f.path }; }
    if (!merging(root, ['--literal-pathspecs', 'add', '--', f.path]).ok) return { ok: false, what: f.path };
  }
  return { ok: true };
}

// --- the landing of a sent-back sprint (D-06): a start settles what lands, a pick cherry-picks it, a suite call proves the tip ---

const lines = (/** @type {string} */ out) => out.split('\n').filter((l) => l !== '');


function noRange(why) {
  return { ok: false, why };
}

/**
 * One story's picks from its recorded range (D-11), or why the range can't be read: the commits on the first-parent line from `last` back to
 * `first`, less the merges, oldest first. A commit that came in through a merge's other parent is the story that built it's, never this one's.
 * @param {string} root @param {string} sprintSha the sprint branch's commit @param {{first: string, last: string}} range
 */
export function readRange(root, sprintSha, { first, last }) {
  for (const sha of [first, last]) {
    const held = git(root, ['merge-base', '--is-ancestor', sha, sprintSha]);
    if (held.timedOut) return failed('read the sprint branch\'s history');
    if (!held.ok) return noRange(`the sprint's branch doesn't hold ${sha.slice(0, 10)}`);
  }
  const line = merging(root, ['rev-list', '--first-parent', '--parents', last]);
  if (!line.ok) return mergeFailed('walk the first-parent line of a range', line.timedOut);
  const commits = lines(line.stdout).map((l) => l.split(' '));
  const at = commits.findIndex((c) => c[0] === first.toLowerCase());
  if (at < 0) return noRange(`its first commit ${first.slice(0, 10)} is not on the first-parent line of its last commit ${last.slice(0, 10)}`);
  if (at === 0) return noRange('its range holds no commit: the first and the last are one');
  return { ok: true, picks: commits.slice(0, at).filter((c) => c.length <= 2).map((c) => c[0]).reverse() };
}

/**
 * The commits a range's pick reads (`readRange`'s, oldest first) with their subjects, or what `readRange` answers when the range can't be read.
 * @param {string} root @param {string} sprintSha the sprint branch's commit @param {{first: string, last: string}} range
 */
export function rangeSubjects(root, sprintSha, range) {
  const read = readRange(root, sprintSha, range);
  if (read.ok === false) return read;
  if (read.picks.length === 0) return { ok: true, commits: /** @type {{id: string, subject: string}[]} */ ([]) };
  const got = git(root, ['log', '--no-walk=unsorted', '--format=%H%x00%s', ...read.picks, '--']);
  if (!got.ok) return failed(got.timedOut ? 'answer in time' : 'read the subjects of a range');
  const commits = lines(got.stdout).map((l) => { const [id, ...rest] = l.split('\0'); return { id, subject: rest.join('\0') }; });
  return { ok: true, commits };
}

/**
 * The full ID of the commit a value names, or why it names none. A value that starts with a dash or holds a control character is never handed to git.
 * @param {string} root @param {string} value
 */
export function readCommit(root, value) {
  if (typeof value !== 'string' || value === '' || value.startsWith('-') || /[\u0000-\u001f]/.test(value)) return noRange(`${JSON.stringify(value)} names no commit`);
  const got = git(root, ['rev-parse', '--verify', '--quiet', `${value}^{commit}`]);
  if (got.timedOut) return failed('answer in time');
  const sha = got.stdout.trim();
  return got.ok && sha !== '' ? { ok: true, sha } : noRange(`${JSON.stringify(value)} names no commit`);
}

/**
 * The commits on a range's first-parent line, from its `last` back to its `first` and both included, newest first; empty when `first` isn't on that line.
 * `merges` are the ones among them with two parents or more, which a landing's pick (`readRange`) never takes.
 * @param {string} root @param {{first: string, last: string}} range
 */
export function rangeLine(root, { first, last }) {
  const got = merging(root, ['rev-list', '--first-parent', '--parents', last]);
  if (!got.ok) return mergeFailed('walk the first-parent line of a range', got.timedOut);
  const commits = lines(got.stdout).map((l) => l.split(' '));
  const at = commits.findIndex((c) => c[0] === first.toLowerCase());
  const line = at < 0 ? [] : commits.slice(0, at + 1);
  return { ok: true, ids: line.map((c) => c[0]), merges: line.filter((c) => c.length > 2).map((c) => c[0]) };
}

const FULL_ID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;

/** `git merge-tree --write-tree` with its exit status, which exit 1 (conflicts) needs told apart from a failure; `status` is null on a kill or a spawn error. @param {string} root @param {string} a @param {string} b */
function mergeTree(root, a, b) {
  try {
    const stdout = execFileSync('git', ['merge-tree', '--write-tree', a, b], { cwd: root, timeout: MERGE_TIMEOUT_MS, killSignal: 'SIGKILL', encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'], maxBuffer: LIST_BYTES });
    return { status: 0, stdout, timedOut: false };
  } catch (e) {
    const err = /** @type {{status?: number | null, signal?: string, stdout?: string}} */ (e || {});
    return { status: typeof err.status === 'number' ? err.status : null, stdout: typeof err.stdout === 'string' ? err.stdout : '', timedOut: err.signal === 'SIGKILL' };
  }
}

/**
 * The commits `built` holds past a story's `last`, oldest first, for a result ruled at a commit past the story's own last. `holds` is false when `built` isn't a
 * full commit ID, names no commit, or doesn't hold `last`. Each commit says whether it is `plain`: a merge whose tree differs from `git merge-tree --write-tree` of
 * its two parents only under the agile folder, or a commit that changes only paths there. A merge with conflicts (merge-tree exit 1) is never plain; one merge-tree
 * cannot run (a timeout, any other exit) is a git failure, not a stray commit.
 * @param {string} root @param {{last: string, built: string, agile: string}} what `agile` is the agile folder's path
 */
export function commitsPast(root, { last, built, agile }) {
  if (!FULL_ID.test(built) || !FULL_ID.test(last)) return { ok: true, holds: false, commits: [] };
  const held = merging(root, ['merge-base', '--is-ancestor', last, built]);
  if (held.timedOut) return mergeFailed('read the sprint branch\'s history', true);
  if (!held.ok) return { ok: true, holds: false, commits: [] };
  const list = merging(root, ['rev-list', '--topo-order', '--reverse', '--parents', built, `^${last}`, '--']);
  if (!list.ok) return mergeFailed('list the commits past a story\'s build', list.timedOut);
  const top = merging(root, ['rev-parse', '--show-prefix']);
  if (!top.ok) return mergeFailed('find the project inside its repository', top.timedOut);
  const folder = `${top.stdout.trim()}${relative(root, agile).split(sep).join('/')}/`;
  /** @param {string[]} args */
  const under = (args) => {
    const got = merging(root, ['diff-tree', '-r', '--name-only', '-z', '--no-commit-id', '--root', '--ignore-submodules=none', ...args]);
    return got.ok && got.stdout.split('\0').every((p) => p === '' || p.startsWith(folder));
  };
  const commits = [];
  for (const l of lines(list.stdout)) {
    const [id, ...parents] = l.split(' ');
    if (parents.length === 2) {
      const tree = mergeTree(root, parents[0], parents[1]);
      if (tree.timedOut || (tree.status !== 0 && tree.status !== 1)) return mergeFailed('merge a commit\'s two parents to read what its merge added', tree.timedOut);
      commits.push({ id, plain: tree.status === 0 && under([tree.stdout.split('\n')[0], `${id}^{tree}`]) });
    } else {
      commits.push({ id, plain: parents.length < 2 && under([id]) });
    }
  }
  return { ok: true, holds: true, commits };
}

/** Where each commit of `sha`'s history sits, oldest first, so two ranges' last commits can be put in order. @param {string} root @param {string} sha */
export function historyRanks(root, sha) {
  const got = merging(root, ['rev-list', '--topo-order', '--reverse', sha]);
  if (!got.ok) return mergeFailed('read the sprint branch\'s history', got.timedOut);
  return { ok: true, rank: new Map(lines(got.stdout).map((c, i) => [c, i])) };
}

// A resumed landing must also see reviews that the checked-out branch already shares.
export function sprintReviewsAt(root, tip, dir) {
  const tree = merging(root, ['--literal-pathspecs', 'ls-tree', '-z', tip, '--', `${dir}/`]);
  if (!tree.ok) return mergeFailed('list the sprint reviews', tree.timedOut);
  const files = [];
  for (const line of tree.stdout.split('\0')) {
    const [meta, full] = line.split('\t');
    if (!full?.startsWith(`${dir}/`)) continue;
    const path = full.slice(dir.length + 1);
    if (!/^(REVIEW|ADJUDICATION)-diff-/.test(path)) continue;
    if (!meta.startsWith('100')) return failed(`read ${full} as a regular file`);
    const blob = merging(root, ['cat-file', 'blob', meta.split(' ')[2]]);
    if (!blob.ok) return mergeFailed(`read ${full}`, blob.timedOut);
    const change = newestChange(root, tip, full);
    if (change.ok === false) return change;
    files.push({ path, text: blob.stdout, change: change.sha });
  }
  return { ok: true, files };
}

/** A glob metacharacter in a path is the path's, so it is escaped; the `*` of the sprint folder is the one thing left to match. @param {string} p */
const exclusionOf = (p) => p.replace(/[\\?[\]]/g, '\\$&');

/**
 * Makes git ignore the landing's working files through the repository's own `info/exclude`, at the path git gives for it, so a linked worktree reaches
 * the shared one. Adds the one line when it isn't there and leaves every other byte alone. No tracked file is written.
 * @param {string} root @param {string} glob the working files' glob, relative to `root`
 */
export function ignoreLandingFiles(root, glob) {
  const where = git(root, ['rev-parse', '--git-path', 'info/exclude']);
  const prefix = git(root, ['rev-parse', '--show-prefix']);
  if (!where.ok || where.stdout.trim() === '' || !prefix.ok) return failed('find the repository\'s exclude file');
  const file = resolve(root, where.stdout.trim());
  const line = `/${prefix.stdout.trim()}${exclusionOf(glob)}`;
  /** @type {string} */
  let had = '';
  try { had = readFileSync(file, 'utf8'); } catch (e) { if (/** @type {any} */ (e)?.code !== 'ENOENT') return failed('read the repository\'s exclude file'); }
  if (had.split('\n').includes(line)) return { ok: true, added: false };
  makeDir(dirname(file));
  appendFile(file, `${had === '' || had.endsWith('\n') ? '' : '\n'}${line}\n`);
  return { ok: true, added: true };
}

/** Git's own word on the tracked files: a refusal when one has an uncommitted change. @param {string} root @param {string} did what the call would have done */
export function dirtyTracked(root, did) {
  const dirty = merging(root, ['status', '--porcelain', '--untracked-files=no']);
  if (!dirty.ok) return mergeFailed('read the working tree', dirty.timedOut);
  if (dirty.stdout.trim() === '') return { ok: true };
  return { ok: false, reason: 'dirty-tree', detail: `tracked files have uncommitted changes:\n${dirty.stdout.trimEnd()}`,
    hint: `commit or stash them, then re-run; nothing was ${did}` };
}

/**
 * The verifier's own rule for a clean checkout, kept for the landing's suite: a refusal when an untracked file git doesn't ignore sits outside the planning folder. A file the picked code
 * depends on, carried across a switch, would pass a suite that a clean release checkout fails. `planning` is the planning folder from `root`, and `root` may sit below the repository's top.
 * @param {string} root @param {string} planning @param {string} did what the call would have done
 */
export function untrackedOutside(root, planning, did) {
  const at = place(root);
  if (at.ok === false) return at;
  // a clean checkout is the whole repository, so the status reads from its top, and the planning folder is a literal path from there
  const skip = planning === '' || planning.startsWith('..') || isAbsolute(planning) ? [] : [`:(top,exclude,literal)${at.prefix}${planning}`];
  // the host parks the worktrees Cadence's workflow agents ran in here; none of it is the branch's
  skip.push(':(top,exclude,literal).claude/worktrees');
  const seen = merging(root, ['--no-optional-locks', 'status', '--porcelain', '-z', '--untracked-files=all', '--', ':/', ...skip]);
  if (!seen.ok) return mergeFailed('read the working tree', seen.timedOut);
  const loose = seen.stdout.split('\0').filter((e) => e.startsWith('?? ')).map((e) => e.slice(3));
  if (loose.length === 0) return { ok: true };
  return { ok: false, reason: 'untracked-files', detail: `untracked files outside ${planning || 'the planning folder'}, which a clean checkout of the branch wouldn't have: ${loose.join(', ')}`,
    hint: `commit them, ignore them or move them out of the way, then re-run; nothing was ${did}` };
}

/**
 * Everything the verifier's clean-tree rule reads (BL-51): each path `git status` lists outside the planning folder and the host's worktrees, from the repository's top, whether git
 * tracks it, and a mark of what it holds now. A rename or copy lists its source too. `planning` and `root` are as `untrackedOutside` takes them.
 * @param {string} root @param {string} planning
 * @returns {{ok: true, paths: {path: string, tracked: boolean, hash: string}[]} | GitRefusal}
 */
export function dirtyOutside(root, planning) {
  const at = place(root);
  if (at.ok === false) return at;
  const skip = planning === '' || planning.startsWith('..') || isAbsolute(planning) ? [] : [`:(top,exclude,literal)${at.prefix}${planning}`];
  skip.push(':(top,exclude,literal).claude/worktrees');
  const seen = merging(root, ['--no-optional-locks', 'status', '--porcelain', '-z', '--untracked-files=all', '--', ':/', ...skip]);
  if (!seen.ok) return mergeFailed('read the working tree', seen.timedOut);
  const fields = seen.stdout.split('\0');
  /** @type {{path: string, tracked: boolean, hash: string}[]} */
  const paths = [];
  for (let i = 0; i < fields.length; i++) {
    const entry = fields[i];
    if (entry.length < 4) continue;
    const names = [entry.slice(3)];
    // -z puts a rename's source in the next field, not after an arrow
    if (/[RC]/.test(entry.slice(0, 2)) && i + 1 < fields.length) names.push(fields[++i]);
    for (const path of names) paths.push({ path, tracked: !entry.startsWith('??'), hash: contentMark(`${at.top}/${path}`) });
  }
  return { ok: true, paths };
}

/**
 * What a path holds: a SHA-256 of its bytes, a link's target, `deleted` when nothing is there, or `unhashable` for a folder or a file that
 * can't be read, which never matches, so it blocks as it always did.
 * @param {string} file
 */
function contentMark(file) {
  let st;
  try { st = lstatSync(file); } catch (e) { return /** @type {any} */ (e).code === 'ENOENT' || /** @type {any} */ (e).code === 'ENOTDIR' ? 'deleted' : 'unhashable'; }
  try {
    if (st.isSymbolicLink()) return `link:${readlinkSync(file)}`;
    if (!st.isFile()) return 'unhashable';
    const bytes = readFileSync(file);
    return createHash('sha256').update(bytes).digest('hex');
  } catch { return 'unhashable'; }
}

/** HEAD's commit, or the refusal. @param {string} root */
/** Whether `ref` holds the commit: `held`, or the refusal. @param {string} root @param {string} ref @param {string} sha @param {string} name what to call `ref` in a refusal */
function holdsAt(root, ref, sha, name) {
  const unseen = merging(root, ['rev-list', '--max-count=1', sha, `^${ref}`, '--']);
  return unseen.ok ? { ok: /** @type {const} */ (true), held: unseen.stdout.trim() === '' } : mergeFailed(`tell whether ${sha.slice(0, 10)} is already in ${name}`, unseen.timedOut);
}

/** Whether the local branch holds the commit, read from the branch's own ref and not from HEAD: `held`, or the refusal. @param {string} root @param {string} branch @param {string} sha */
export function branchHolds(root, branch, sha) {
  return holdsAt(root, `refs/heads/${branch}`, sha, branch);
}

/** Whether the commit `tip` holds `sha`, for a caller that read a branch once and keeps asking about that commit while the branch's ref may move: `held`, or the refusal. @param {string} root @param {string} tip @param {string} sha */
export function commitHolds(root, tip, sha) {
  return holdsAt(root, tip, sha, tip.slice(0, 10));
}

/** @typedef {{kind: 'none' | 'annotated' | 'lightweight' | 'under', commit: string | null}} TagState */

/**
 * What the version is as a tag, local refs only: `none`, `annotated` or `lightweight` with the commit it names, or `under` when only a tag below it (`1.0.0/rc1`) is there.
 * The name is the caller's to have checked as a version git takes as a tag.
 * @param {string} root @param {string} name @returns {({ok: true} & TagState) | GitRefusal}
 */
export function readTagState(root, name) {
  const full = `refs/tags/${name}`;
  const got = git(root, ['for-each-ref', '--format=%(refname)%09%(objecttype)%09%(objectname)%09%(*objectname)', full]);
  if (!got.ok) return failed(`list the tag ${name}`);
  let under = false;
  for (const line of lines(got.stdout)) {
    const [ref, type, object, peeled] = line.split('\t');
    if (ref === full) return { ok: true, kind: type === 'tag' ? 'annotated' : 'lightweight', commit: peeled || object };
    if (ref.startsWith(`${full}/`)) under = true;
  }
  return { ok: true, kind: under ? 'under' : 'none', commit: null };
}

/**
 * The newest commit reachable from `tip` that changed the file `rel` (from the project's folder), null when none did: a release's record is committed once, so this is the commit that holds it.
 * @param {string} root @param {string} tip @param {string} rel @returns {{ok: true, sha: string | null} | GitRefusal}
 */
export function newestChange(root, tip, rel) {
  const got = git(root, ['--literal-pathspecs', 'log', '--max-count=1', '--no-show-signature', '--format=%H', tip, '--', rel]);
  if (!got.ok) return failed(got.timedOut ? 'answer in time' : `read the history of ${rel}`);
  return { ok: true, sha: lines(got.stdout).find((l) => /^[0-9a-f]{40,64}$/.test(l)) ?? null };
}

/**
 * Where a release stands on main (D-18), asked of main's commit and the release's commit `pin` and nothing else: whether main holds the pin, the release's commit on main, the version's tag, and
 * whether that tag is the release's own. An annotated tag of the version on a commit that main holds and that holds the pin is the release's, however main took it (a merge of Cadence's, a
 * fast-forward, a host's request merge): `merge` is the tag's commit. With no such tag, `merge` is the newest commit on main's first-parent line whose second parent is the pin, or the pin itself where
 * main reached it by a fast-forward, and a tag is the release's only when it names that commit. A `pin` that is no commit here is held by nobody. Main holding the pin with neither is refused as
 * `merged-outside` for every caller, until an annotated tag of the version on a commit that main holds and that holds the pin names the release's commit.
 * @param {string} root @param {{mainTip: string, version: string, pin: string | null}} at
 * @returns {{ok: true, merged: boolean, merge: string | null, tag: TagState, own: boolean} | GitRefusal}
 */
export function releaseStanding(root, { mainTip, version, pin }) {
  const tag = readTagState(root, version);
  if (tag.ok === false) return tag;
  const real = pin !== null && merging(root, ['cat-file', '-e', `${pin}^{commit}`]).ok;
  const held = real ? commitHolds(root, mainTip, /** @type {string} */ (pin)) : { ok: /** @type {const} */ (true), held: false };
  if (held.ok === false) return held;
  /** @type {string | null} */
  let merge = null;
  if (held.held) {
    // the tag, when it is an annotated one that main holds and that holds the pin, says which commit is the release's, and no merge commit of Cadence's is looked for: a host's request merge leaves the tagged commit on the merge's second-parent side
    if (tag.kind === 'annotated' && tag.commit !== null) {
      const onMain = commitHolds(root, mainTip, tag.commit);
      if (onMain.ok === false) return onMain;
      if (onMain.held) {
        const hasPin = commitHolds(root, tag.commit, /** @type {string} */ (pin));
        if (hasPin.ok === false) return hasPin;
        if (hasPin.held) merge = tag.commit;
      }
    }
    if (merge === null) {
      const line = merging(root, ['rev-list', '--first-parent', '--parents', mainTip]);
      if (!line.ok) return mergeFailed('read main\'s first-parent line', line.timedOut);
      for (const l of lines(line.stdout)) {
        const [commit, , second] = l.split(' ');
        if (second === pin || commit === pin) { merge = commit; break; }
      }
    }
    if (merge === null) {
      return { ok: false, reason: 'merged-outside', detail: `main holds the release's commit ${/** @type {string} */ (pin).slice(0, 10)} through a merge made outside Cadence, so there is no merge commit of Cadence's to tag`,
        hint: `make the tag by hand on the commit of main's first-parent line that took it (git rev-list --first-parent), git tag -a '${version}' <commit>, then re-run: that commit is then the release's; nothing was changed` };
    }
  }
  const { kind, commit } = tag;
  return { ok: true, merged: held.held, merge, tag: { kind, commit }, own: kind === 'annotated' && merge !== null && commit === merge };
}

/**
 * The paths that differ between two commits and sit outside `dir` (from the project's folder), as git prints them from the repository's top. Renames are not followed.
 * @param {string} root @param {{from: string, to: string, dir: string}} what @returns {{ok: true, paths: string[]} | GitRefusal}
 */
export function pathsOutside(root, { from, to, dir }) {
  const at = place(root);
  if (at.ok === false) return at;
  const got = merging(root, ['diff', '--name-only', '--no-renames', '--no-ext-diff', '--no-relative', '--ignore-submodules=none', '-z', from, to, '--']);
  if (!got.ok) return mergeFailed(`list what changed between ${from.slice(0, 10)} and ${to.slice(0, 10)}`, got.timedOut);
  const folder = `${at.prefix}${dir}/`;
  return { ok: true, paths: got.stdout.split('\0').filter((p) => p !== '' && !p.startsWith(folder)) };
}

/**
 * What git's merge of `from` into `into` makes, without making one: the tree it gives and, when the sides collide, the files that collide. Directory renames are off, as the merge's are.
 * @param {string} root @param {string} into @param {string} from @returns {{ok: true, tree: string, conflicts: string[]} | GitRefusal}
 */
function mergeTreeOf(root, into, from) {
  const got = spawnSync('git', ['-c', 'merge.directoryRenames=false', 'merge-tree', '--write-tree', '-z', '--name-only', '--no-messages', into, from],
    { cwd: root, encoding: 'utf8', timeout: MERGE_TIMEOUT_MS, killSignal: 'SIGKILL', maxBuffer: LIST_BYTES, stdio: ['ignore', 'pipe', 'ignore'] });
  // 0 is a clean merge and 1 a merge with collisions; anything else is git failing
  if (got.error || (got.status !== 0 && got.status !== 1)) return mergeFailed(`work out what merging ${from.slice(0, 10)} into ${into.slice(0, 10)} makes`, /** @type {any} */ (got.error)?.code === 'ETIMEDOUT');
  const [tree, ...names] = got.stdout.split('\0');
  return { ok: true, tree, conflicts: got.status === 1 ? names.filter((n) => n !== '') : [] };
}

/**
 * The paths, outside `dir`, where merging the release's commit `pin` into main's commit `mainTip` makes a tree other than merging the commit it was cut at, `cutAt`, would: what the
 * merge applies that the record's stories don't account for. It is what git's merge makes, whatever the history between (a merge base past or beside the cut, a criss-cross). A merge of
 * `pin` that collides is `collision`, naming the files; a cut that collides where the pin doesn't means the release branch settled something after the cut, and those files are the paths.
 * @param {string} root @param {{mainTip: string, cutAt: string, pin: string, dir: string, version: string}} what @returns {{ok: true, paths: string[]} | (GitRefusal & {files?: string[]})}
 */
export function appliedOutside(root, { mainTip, cutAt, pin, dir, version }) {
  const merged = mergeTreeOf(root, mainTip, pin);
  if (merged.ok === false) return merged;
  if (merged.conflicts.length) {
    return { ok: false, reason: 'collision', files: merged.conflicts, detail: `the release ${version} and main changed the same lines: ${merged.conflicts.join(', ')}`,
      hint: 'fix the collision on a branch of its own, or have an agent fix it and go through the diff review; nothing was merged' };
  }
  const cut = mergeTreeOf(root, mainTip, cutAt);
  if (cut.ok === false) return cut;
  if (cut.conflicts.length) return { ok: true, paths: cut.conflicts };
  return pathsOutside(root, { from: cut.tree, to: merged.tree, dir });
}

/**
 * An annotated tag at a commit, its message the text of a file this call writes in the repository's own folder and removes: the text never rides a command line. The tag is never moved, so a name that exists fails.
 * @param {string} root @param {string} name @param {string} commit @param {string} text @returns {{ok: true} | GitRefusal}
 */
export function makeTag(root, name, commit, text) {
  const dir = git(root, ['rev-parse', '--absolute-git-dir']);
  if (!dir.ok || dir.stdout.trim() === '') return failed(dir.timedOut ? 'answer in time' : 'find the repository');
  const file = `${dir.stdout.trim()}/cadence-tag-${process.pid}.msg`;
  try {
    atomicWrite(file, text);
    // verbatim: git's default would strip a line of the notes that starts with the comment character
    const made = gitWrite(root, ['tag', '--annotate', '--cleanup=verbatim', '--file', file, name, commit]);
    return made.ok ? { ok: true } : failed(`make the tag ${name}${made.stderr ? '\n' + made.stderr : ''}`);
  } finally {
    try { unlinkFile(file); } catch { /* the write never made it */ }
  }
}

/**
 * Whether every file that differs between two commits sits under `dir` (from the project's folder): a move of a branch that only changed records
 * changes nothing a suite ran against. Renames are not followed, so a file moved out of the folder counts on both sides.
 * @param {string} root @param {{from: string, to: string, dir: string}} what @returns {{ok: true, only: boolean} | GitRefusal}
 */
export function changedOnlyUnder(root, { from, to, dir }) {
  const at = place(root);
  if (at.ok === false) return at;
  // a gitlink bump counts as a change whatever diff.ignoreSubmodules or .gitmodules say
  const got = merging(root, ['diff', '--name-only', '--no-renames', '--no-ext-diff', '--no-relative', '--ignore-submodules=none', '-z', from, to, '--']);
  if (!got.ok) return mergeFailed('list what the release branch changed since the landing started', got.timedOut);
  const folder = `${at.prefix}${dir}/`;
  return { ok: true, only: got.stdout.split('\0').every((p) => p === '' || p.startsWith(folder)) };
}

/**
 * The commit a merge of `b` into `a` is made from, '' when they share none: the endpoints of a branch say nothing about it when the branch took a commit of the other and undid it.
 * @param {string} root @param {string} a @param {string} b @returns {{ok: true, sha: string} | GitRefusal}
 */
export function mergeBaseOf(root, a, b) {
  const got = merging(root, ['merge-base', a, b]);
  if (got.ok) return { ok: true, sha: got.stdout.trim() };
  return got.timedOut || got.stdout.trim() !== '' ? mergeFailed('find where the release branch and the landing branch meet', got.timedOut) : { ok: true, sha: '' };
}

// a remote answers over the network, so it gets the merge's time, not a local ref read's
const remoteGit = (/** @type {string} */ root, /** @type {string[]} */ args) => boundedRun('git', args, { cwd: root, timeout: MERGE_TIMEOUT_MS });

/** @param {string} remote @param {string} what @param {boolean} timedOut @returns {GitRefusal} */
const remoteFailed = (remote, what, timedOut) => ({ ok: false, reason: 'remote-failed', detail: `git couldn't ${what} on ${remote}${timedOut ? ' in time' : ''}`,
  hint: `check that ${remote} can be reached and pushed to, then re-run; the local branch was kept` });

/**
 * The remote a branch is deleted from: its upstream's remote, else origin, else null when neither is configured. Only a name `git remote` lists is answered, so it never reaches git as a URL or an option.
 * @param {string} root @param {string} name @returns {{ok: true, remote: string | null} | GitRefusal}
 */
export function branchRemote(root, name) {
  const list = git(root, ['remote']);
  if (!list.ok) return failed('list the remotes');
  const remotes = lines(list.stdout);
  const up = git(root, ['config', '--get', `branch.${name}.remote`]);
  const own = up.ok ? up.stdout.trim() : '';
  return { ok: true, remote: remotes.includes(own) ? own : remotes.includes('origin') ? 'origin' : null };
}

/**
 * The commit a remote's branch points at, null when the remote has no such branch.
 * @param {string} root @param {string} remote a name `branchRemote` answered @param {string} name @returns {{ok: true, sha: string | null} | GitRefusal}
 */
export function readRemoteBranch(root, remote, name) {
  const full = `refs/heads/${name}`;
  const got = remoteGit(root, ['ls-remote', '--heads', remote, full]);
  if (!got.ok) return remoteFailed(remote, `read ${name}`, got.timedOut);
  const line = lines(got.stdout).find((l) => l.endsWith(`\t${full}`));
  return { ok: true, sha: line ? line.split('\t')[0] : null };
}

/** Whether this repository has the commit, so a question about what holds it can be asked. @param {string} root @param {string} sha */
export function hasCommit(root, sha) {
  return /^[0-9a-f]{40,64}$/.test(sha) && git(root, ['cat-file', '-e', `${sha}^{commit}`]).ok;
}

/**
 * Deletes a remote's branch only while it is still at `at`: the lease refuses one somebody pushed to since it was read.
 * @param {string} root @param {string} remote @param {string} name @param {string} at @returns {{ok: true} | GitRefusal}
 */
export function deleteRemoteBranch(root, remote, name, at) {
  const got = remoteGit(root, ['push', `--force-with-lease=refs/heads/${name}:${at}`, remote, `:refs/heads/${name}`]);
  return got.ok ? { ok: true } : remoteFailed(remote, `delete ${name}`, got.timedOut);
}

/**
 * Deletes a local branch only while it points at `at`, and never one checked out in a worktree, whose files would stay behind it.
 * @param {string} root @param {string} name @param {string} at @returns {{ok: true} | GitRefusal}
 */
export function deleteLocalBranch(root, name, at) {
  const trees = git(root, ['worktree', 'list', '--porcelain']);
  if (!trees.ok) return failed('list the worktrees');
  if (trees.stdout.split('\n').includes(`branch refs/heads/${name}`)) {
    return { ok: false, reason: 'branch-checked-out', detail: `${name} is checked out in a worktree of this repository`,
      hint: `switch that worktree to another branch, then re-run; ${name} was kept` };
  }
  if (!git(root, ['update-ref', '-d', `refs/heads/${name}`, at]).ok) return failed(`delete the branch ${name}, which may have moved since it was read`);
  git(root, ['config', '--remove-section', `branch.${name}`]);
  return { ok: true };
}

/**
 * Deletes a branch only while it points at the commit the landing read for it, with HEAD on another branch. A branch already gone is passed over,
 * and one of that name anywhere else is kept: the delete is forced, so it would lose whatever that branch holds. That refusal is `sprint-branch-kept`,
 * not the finish's `sprint-branch-moved`, which is the gate before any merge and which review.md starts the landing again on.
 * @param {string} root @param {string} name @param {string} at
 */
export function deleteBranchAt(root, name, at) {
  const had = readBranch(root, name);
  if (had.ok === false) return had;
  if (had.sha === null) return { ok: /** @type {const} */ (true), deleted: false };
  if (had.sha !== at) {
    return { ok: /** @type {const} */ (false), reason: 'sprint-branch-kept', detail: `${name} is at ${had.sha.slice(0, 10)}, and the landing read it at ${at.slice(0, 10)}`,
      hint: `the merge is made and the stories are back; ${name} isn't the branch this landing read, so it was kept: look at what it holds, delete it with git branch -D ${name} if it can go, then re-run` };
  }
  // update-ref skips the refusal git branch makes for a branch checked out in a worktree, so that is read here
  const trees = git(root, ['worktree', 'list', '--porcelain']);
  if (!trees.ok) return failed('list the worktrees');
  if (trees.stdout.split('\n').includes(`branch refs/heads/${name}`)) {
    return { ok: /** @type {const} */ (false), reason: 'sprint-branch-checked-out', detail: `${name} is checked out in a worktree of this repository`,
      hint: `switch that worktree to another branch, then re-run; ${name} was kept` };
  }
  // the old value makes the delete atomic: a ref that moved since the read is not deleted
  const gone = git(root, ['update-ref', '-d', `refs/heads/${name}`, at]);
  if (!gone.ok) return failed(`delete the branch ${name}, which may have moved since the landing read it`);
  git(root, ['config', '--remove-section', `branch.${name}`]);
  return { ok: /** @type {const} */ (true), deleted: true };
}

/**
 * D-35: drops a started landing's branch, under the lock a pick and a merge take, so it never runs while one does. Every check comes first and
 * `remove` (the landing's working files) runs only once they have passed, then the branch goes last, at the commit this call read for it, so a ref that
 * moved since is kept. A call that stops between the two leaves a branch and no landing file, never a file naming a branch that is gone. Nothing is
 * checked out (D-14). `branch` is '' for a landing that had nothing to land. The answer's `deleted` says whether a branch went.
 * @param {string} root @param {{branch: string, release: string, picked: string, sprintBranch: string, sprintTip: string}} what @param {() => void} remove
 */
export function dropLandingBranch(root, what, remove) {
  return underMergeLock(root, () => dropLocked(root, what, remove), 'dropped');
}

export function sprintChanges(root, before, tip) {
  if (tip === null || before === tip) return { ok: true, commits: [] };
  const log = merging(root, ['rev-list', '--reverse', `${before}..${tip}`, '--']);
  return log.ok ? { ok: true, commits: lines(log.stdout) } : failed('list new commits on the sprint branch');
}

function dropLocked(root, { branch, release, picked, sprintBranch, sprintTip }, remove) {
  const stay = (reason, detail, hint) => ({ ok: /** @type {const} */ (false), reason, detail, hint: `${hint}; nothing was dropped` });
  const on = readCurrentBranch(root);
  if (branch !== '' && on === branch) {
    return stay('on-landing-branch', `HEAD is on ${branch}, which can't be deleted while it is checked out`, `run git switch ${sprintBranch}, then re-run`);
  }
  // the finish deletes the sprint's branch last, so a branch that is gone says the finish has run
  const sprint = readBranch(root, sprintBranch);
  if (sprint.ok === false) return sprint;
  if (sprint.sha === null) {
    return stay('landing-merged', `${sprintBranch} doesn't exist, so the landing's finish has run`, 'the finish is what is left: re-run agile.mjs sprint landing-finish with HEAD on the release branch');
  }
  if (picked !== '') {
    const held = branchHolds(root, release, picked);
    if (held.ok === false) return held;
    if (held.held) {
      return stay('landing-merged', `${release} already holds ${picked.slice(0, 10)}, the commit the landing's pick made, so the finish has made its merge`, `the finish is what is left: re-run agile.mjs sprint landing-finish with HEAD on ${release}`);
    }
  }
  /** @type {string | null} */
  let at = null;
  if (branch !== '') {
    const had = readBranch(root, branch);
    if (had.ok === false) return had;
    at = had.sha;
    if (at !== null) {
      const trees = git(root, ['worktree', 'list', '--porcelain']);
      if (!trees.ok) return failed('list the worktrees');
      if (trees.stdout.split('\n').includes(`branch refs/heads/${branch}`)) {
        return stay('landing-checked-out', `${branch} is checked out in another worktree of this repository`, `switch that worktree to another branch, then re-run`);
      }
    }
  }
  const changes = sprintChanges(root, sprintTip, sprint.sha);
  if (!changes.ok) return changes;
  let saved_branch = null;
  if (sprint.sha !== sprintTip) {
    saved_branch = `${sprintBranch}-saved-${sprint.sha.slice(0, 12)}`;
    const kept = makeBranch(root, saved_branch, sprint.sha);
    if (!kept.ok) return kept;
    if (kept.sha !== sprint.sha) return stay('branch-taken', `${saved_branch} is already at ${kept.sha}`, 'rename the existing branch and re-run');
  }
  remove();
  if (at === null) return { ...changes, saved_branch, deleted: false };
  const gone = git(root, ['update-ref', '-d', `refs/heads/${branch}`, at]);
  if (!gone.ok) {
    return { ok: false, reason: 'landing-branch-moved', detail: `${branch} moved off ${at.slice(0, 10)} while the landing was dropped, so it was kept`,
      hint: `the landing's files are gone: look at what ${branch} holds, delete it with git branch -D ${branch} if it can go, then start the landing again` };
  }
  git(root, ['config', '--remove-section', `branch.${branch}`]);
  return { ...changes, saved_branch, deleted: true };
}


export function headCommit(root) {
  const got = git(root, ['rev-parse', 'HEAD']);
  return got.ok ? { ok: true, sha: got.stdout.trim() } : mergeFailed('read HEAD', got.timedOut);
}

/**
 * The files under `dir` that differ between two commits, each with its mode and blob ID after (the zero ID when the file is gone), paths relative to `dir`.
 * Nothing is read from a blob here. `dir` is from the project's folder, which may sit below the repository's top. @param {string} root @param {string} from @param {string} to @param {string} dir
 * @returns {{ok: true, changes: {path: string, mode: string, id: string, gone: boolean}[]} | GitRefusal}
 */
function dirDiff(root, from, to, dir) {
  const at = place(root);
  if (at.ok === false) return at;
  // the pathspec reads from the project's folder and --relative from the repository's top
  const raw = merging(root, ['--literal-pathspecs', 'diff', '--raw', '--no-abbrev', '--no-renames', '--no-ext-diff', '-z', `--relative=${at.prefix}${dir}`, from, to, '--', dir]);
  if (!raw.ok) return mergeFailed('list what the two branches changed', raw.timedOut);
  const parts = raw.stdout.split('\0').filter((p) => p !== '');
  /** @type {{path: string, mode: string, id: string, gone: boolean}[]} */
  const changes = [];
  for (let i = 0; i + 1 < parts.length; i += 2) {
    const [, mode, , id, status] = parts[i].split(' ');
    changes.push({ path: parts[i + 1], mode, id, gone: status === 'D' });
  }
  return { ok: true, changes };
}

/**
 * The commit where `tip` left the branch `from` (HEAD unless a commit is named) is on. A history where the two have more than one best common ancestor (each merged
 * the other's side branch) has no one commit they left at, and the files each changed since depend on which is taken, so it is refused. @param {string} root @param {string} tip @param {string} [from]
 */
function leftAt(root, tip, from = 'HEAD') {
  const base = merging(root, ['merge-base', '--all', from, tip]);
  if (!base.ok || base.stdout.trim() === '') return mergeFailed('find where the sprint\'s branch left the release branch', base.timedOut);
  const bases = lines(base.stdout);
  if (bases.length > 1) {
    return { ok: /** @type {const} */ (false), reason: 'ambiguous-base', detail: `the sprint's branch and the release branch have ${bases.length} best common ancestors (${bases.map((b) => b.slice(0, 10)).join(', ')}), so there is no one commit the sprint's branch left at`,
      hint: 'merge the release branch into the sprint\'s branch so the two share one, then re-run (a landing starts over); nothing was merged' };
  }
  return { ok: /** @type {const} */ (true), base: bases[0] };
}

/**
 * What a branch changed under one folder since it left the branch HEAD is on (D-30): every file that differs between the merge base of HEAD and `tip` and
 * `tip` itself, as `tip` holds it, with the paths relative to `dir`. A file `tip` no longer holds has `text` null. A file that is not a regular file there
 * (a link, a submodule), or that isn't UTF-8 text, is refused, since it can't be written back as the bytes it has. Nothing is written.
 * @param {string} root @param {{tip: string, dir: string}} what `dir` is the folder's path from `root`
 * @returns {{ok: true, base: string, files: {path: string, text: string | null}[]} | GitRefusal}
 */
export function changedSince(root, { tip, dir }) {
  const left = leftAt(root, tip);
  if (left.ok === false) return left;
  const diff = dirDiff(root, left.base, tip, dir);
  if (diff.ok === false) return diff;
  /** @type {{path: string, text: string | null}[]} */
  const files = [];
  /** @param {string} detail */
  const refused = (detail) => /** @type {GitRefusal} */ ({ ok: false, reason: 'carry-unsupported', detail, hint: 'the landing carries regular UTF-8 files only; nothing was merged' });
  for (const { path, mode, id, gone } of diff.changes) {
    if (path.includes('\uFFFD')) return refused(`${dir} holds a path whose name isn't UTF-8 (${JSON.stringify(path)}), so it can't be carried`);
    if (gone) { files.push({ path, text: null }); continue; }
    if (mode !== '100644' && mode !== '100755') return refused(`${path} is not a regular file where the sprint's branch has it (mode ${mode}), so it can't be carried`);
    const blob = merging(root, ['cat-file', 'blob', id]);
    if (!blob.ok) return mergeFailed(`read ${path} as the sprint's branch holds it`, blob.timedOut);
    if (blob.stdout.includes('\uFFFD')) return refused(`${path} isn't UTF-8 text, so it can't be carried byte for byte`);
    files.push({ path, text: blob.stdout });
  }
  return { ok: true, base: left.base, files };
}

/**
 * The paths under `dir` that `tip` changed since it left the commit `release`, each with whether `tip` no longer holds it, and the commit it left at. Nothing is read from a blob.
 * @param {string} root @param {{release: string, tip: string, dir: string}} what `dir` is the folder's path from `root`
 * @returns {{ok: true, base: string, paths: {path: string, gone: boolean}[]} | GitRefusal}
 */
export function changedPaths(root, { release, tip, dir }) {
  const left = leftAt(root, tip, release);
  if (left.ok === false) return left;
  const diff = dirDiff(root, left.base, tip, dir);
  if (diff.ok === false) return diff;
  return { ok: true, base: left.base, paths: diff.changes.map(({ path, gone }) => ({ path, gone })) };
}

/**
 * One file's text as three commits hold it: the commit `tip` left `release` at, `release` itself (HEAD or a commit) and `tip`. A commit with no file there gives null.
 * Nothing is written. @param {string} root @param {{release: string, tip: string, path: string}} what `path` is from `root`
 * @returns {{ok: true, shas: {base: string, release: string, sprint: string}, texts: {base: string | null, release: string | null, sprint: string | null}} | GitRefusal}
 */
export function copiesAt(root, { release, tip, path }) {
  const left = leftAt(root, tip, release);
  if (left.ok === false) return left;
  const there = git(root, ['rev-parse', `${release}^{commit}`]);
  if (!there.ok) return failed(there.timedOut ? 'answer in time' : `read ${release}`);
  const shas = { base: left.base, release: there.stdout.trim(), sprint: tip };
  const texts = { base: null, release: null, sprint: null };
  for (const k of /** @type {const} */ (['base', 'release', 'sprint'])) {
    const got = readFileAt(root, shas[k], path);
    if (got.ok === false) return got;
    texts[k] = got.text;
  }
  return { ok: true, shas, texts };
}

/**
 * The files under `dir` that both `tip` and HEAD changed since `tip` left the branch HEAD is on, and changed to different content (D-30): a change the
 * branch took back out, or made the same as `tip`'s, is no change. A path one side made that is a file where the other made a folder of the same name is listed too, both paths.
 * Paths relative to `dir`. Nothing is read from a blob and nothing is written.
 * @param {string} root @param {{tip: string, dir: string}} what
 * @returns {{ok: true, files: string[]} | GitRefusal}
 */
export function changedByBoth(root, { tip, dir }) {
  const left = leftAt(root, tip);
  if (left.ok === false) return left;
  const theirs = dirDiff(root, left.base, tip, dir);
  if (theirs.ok === false) return theirs;
  const mine = dirDiff(root, left.base, 'HEAD', dir);
  if (mine.ok === false) return mine;
  // a file one side made and a folder of the same name the other made can't both be written, so a path that is the other's parent collides too
  const under = (/** @type {string} */ path, /** @type {string} */ parent) => path.startsWith(`${parent}/`);
  const files = new Set();
  for (const c of theirs.changes) {
    for (const m of mine.changes) {
      if (m.path === c.path ? m.id !== c.id : !m.gone && !c.gone && (under(c.path, m.path) || under(m.path, c.path))) { files.add(c.path); files.add(m.path); }
    }
  }
  return { ok: true, files: [...files] };
}


/**
 * The files of a carry whose working copy under `dir` is neither what HEAD holds nor what the carry would write, so writing or removing them loses
 * what no commit has. A file the carry already wrote, as an earlier run of the finish did, is not one. Git says whether a file is what HEAD holds, so a
 * checkout's line-ending conversion is not a change; a link or other special file is one without being read. A folder where the carry writes or removes a file
 * is not judged here, since the carry's own removals may empty it (`carryBlocked` judges it).
 * @param {string} root @param {{dir: string, files: {path: string, text: string | null}[], skip: string[]}} what `skip` paths are ones the finish itself changes after the carry
 */
export function unsavedAt(root, { dir, files, skip }) {
  const clash = [];
  for (const f of files) {
    if (skip.includes(f.path)) continue;
    const at = resolve(root, dir, f.path);
    let here = false;
    try {
      const st = lstatSync(at);
      if (st.isDirectory()) continue;
      if (!st.isFile()) { clash.push(f.path); continue; }
      here = true;
      if (readFileSync(at, 'utf8') === f.text) continue;
    } catch (e) {
      const code = /** @type {any} */ (e)?.code;
      if (code !== 'ENOENT' && code !== 'ENOTDIR') { clash.push(f.path); continue; }
    }
    if (!here && f.text === null) continue;
    const got = merging(root, ['--no-optional-locks', '--literal-pathspecs', 'status', '--porcelain', '--ignored', '--untracked-files=all', '--', `${dir}/${f.path}`]);
    if (!got.ok) return mergeFailed('ask git whether a file holds what no commit has', got.timedOut);
    if (got.stdout.trim() !== '') clash.push(f.path);
  }
  return { ok: /** @type {const} */ (true), files: clash };
}

/** HEAD is on `branch`, or the refusal naming the switch. @param {string} root @param {string} branch @param {string} call the landing call that needs it @param {string} did what it did not do @returns {{ok: true} | GitRefusal} */
export function onLandingBranch(root, branch, call, did) {
  const on = readCurrentBranch(root);
  if (on === branch) return { ok: true };
  return { ok: false, reason: 'wrong-branch', detail: `HEAD is on ${on || 'no branch'}, and the landing's ${call} runs on ${branch}`,
    hint: `run git switch ${branch}, then re-run; nothing was ${did}` };
}

function openPick(root) {
  const got = git(root, ['rev-parse', '-q', '--verify', 'CHERRY_PICK_HEAD']);
  return got.ok ? got.stdout.trim() : null;
}

const pickFailed = (what, timedOut) => ({ ok: false, reason: 'git-failed', detail: `git couldn't ${what}${timedOut ? ' in time' : ''}`,
  hint: 'look at the repository with git status; if a cherry-pick is in progress, git cherry-pick --abort puts it back; then re-run' });

/**
 * Cherry-picks `picks` in order onto the landing branch HEAD is on, one merge or pick at a time in this repository. `base` is the commit the start
 * made the branch at and `done` the tip a finished pick recorded, or ''. A conflict aborts the whole pick, so the branch is back where it was, and
 * answers the files. Nothing is recorded here.
 * @param {string} root @param {{branch: string, base: string, done: string, picks: string[]}} what
 */
export function pickOnto(root, what) {
  return underMergeLock(root, () => pickLocked(root, what), 'picked');
}

function pickLocked(root, { branch, base, done, picks }) {
  const wrong = onLandingBranch(root, branch, 'pick', 'picked');
  if (wrong.ok === false) return wrong;
  const dirty = dirtyTracked(root, 'picked');
  if (dirty.ok === false) return dirty;
  const at = headCommit(root);
  if (at.ok === false) return at;
  const start = at.sha;
  const expected = done || base;
  if (start !== expected) {
    return { ok: false, reason: 'landing-moved', detail: `${branch} is at ${start.slice(0, 10)}, and the landing left it at ${expected.slice(0, 10)}`,
      hint: `something else moved it, or an earlier pick stopped partway: with HEAD on ${branch}, run git reset --hard ${expected} if its commits can go, then re-run; nothing was picked` };
  }
  if (done) return { ok: true, picked: 0, tip: start };
  if (openPick(root) !== null) {
    return { ok: false, reason: 'pick-open', detail: 'a cherry-pick is already in progress in this repository', hint: 'finish it or run git cherry-pick --abort, then re-run; nothing was picked' };
  }
  const added = [];
  for (const sha of picks) {
    const names = merging(root, ['diff-tree', '--root', '-r', '--no-commit-id', '--name-only', '--no-renames', '--diff-filter=d', '-z', sha]);
    if (!names.ok) return mergeFailed('list what a pick would write', names.timedOut);
    added.push(...names.stdout.split('\0').filter((p) => p !== ''));
  }
  // a pick names its side of a conflict by the start of its ID and its subject, which the four characters git's shortest abbreviation holds stand for
  const way = ignoredAmong(root, [...new Set(added)], true, ['HEAD', ...picks.map((p) => p.slice(0, 4))]);
  if (way.ok === false) return way;
  if (way.paths.length) {
    return { ok: false, reason: 'ignored-in-the-way', detail: `the picks would write over ${way.paths.join(', ')}, where this working tree holds an ignored or an untracked file${way.sub ? ' (paths from the project\'s folder)' : ''}`,
      hint: 'move or keep that file somewhere else, then re-run; nothing was picked' };
  }
  if (!picks.length) return { ok: true, picked: 0, tip: start };

  const run = gitWrite(root, ['-c', 'merge.directoryRenames=false', 'cherry-pick', '-x', '--keep-redundant-commits', ...picks]);
  if (run.ok) {
    const now = headCommit(root);
    if (now.ok === false) return now;
    const held = picksHeld(root, { branch, base, tip: now.sha, picks: picks.map((sha) => ({ sha, story: branch })) });
    return held.ok === false ? held : { ok: true, picked: picks.length, tip: now.sha };
  }
  const mine = openPick(root) !== null;
  const listed = mine ? merging(root, ['diff', '--name-only', '--no-relative', '--diff-filter=U', '-z']) : null;
  const files = listed?.ok ? listed.stdout.split('\0').filter((p) => p !== '') : [];
  if (mine && !merging(root, ['cherry-pick', '--abort']).ok) return pickFailed(`abort the pick onto ${branch}`, run.timedOut);
  const back = headCommit(root);
  if (back.ok === false || back.sha !== start || openPick(root) !== null) return pickFailed(`put ${branch} back where it was`, run.timedOut);
  if (files.length) {
    return { ok: false, reason: 'collision', files, detail: `the picks and ${branch} changed the same lines: ${files.join(', ')}`,
      hint: 'fix the collision on a branch of its own, or have an agent fix it and go through the diff review; nothing was picked' };
  }
  const fault = pickFailed(`cherry-pick onto ${branch}`, run.timedOut);
  if (run.stderr) fault.detail += `\n${run.stderr}`;
  return fault;
}

/**
 * Takes the tip of a landing branch whose picks were cherry-picked and settled by hand (D-28), under the lock a pick runs under. It takes it only when
 * HEAD is on the branch, no cherry-pick is open, no tracked file is changed, and the tip descends from `base` and isn't it; the answer's `picked` is the
 * commits the branch holds past `base`. It also takes it only when every one of the landing's `picks` is named there, in order (D-36).
 * Nothing is recorded here, and nothing is changed.
 * @param {string} root @param {{branch: string, base: string, picks: {sha: string, story: string}[]}} what
 */
export function settledOnto(root, what) {
  return underMergeLock(root, () => settledLocked(root, what), 'recorded');
}

function settledLocked(root, { branch, base, picks }) {
  const wrong = onLandingBranch(root, branch, 'pick', 'recorded');
  if (wrong.ok === false) return wrong;
  if (openPick(root) !== null) {
    return { ok: false, reason: 'pick-open', detail: 'a cherry-pick is still in progress in this repository', hint: `finish it with git cherry-pick --continue or end it with git cherry-pick --abort, then re-run; nothing was recorded` };
  }
  const dirty = dirtyTracked(root, 'recorded');
  if (dirty.ok === false) return dirty;
  const at = headCommit(root);
  if (at.ok === false) return at;
  if (at.sha === base) {
    return { ok: false, reason: 'not-settled', detail: `${branch} is still at ${base.slice(0, 10)}, where the start made it, so nothing was settled on it`,
      hint: `cherry-pick the landing's picks onto ${branch}, settle them and commit, then re-run; nothing was recorded` };
  }
  const below = git(root, ['merge-base', '--is-ancestor', base, at.sha]);
  if (below.timedOut) return mergeFailed('read the landing branch\'s history', true);
  if (!below.ok) {
    return { ok: false, reason: 'landing-moved', detail: `${branch} is at ${at.sha.slice(0, 10)}, which doesn't descend from ${base.slice(0, 10)}, where the start made it`,
      hint: `with HEAD on ${branch}, run git reset --hard ${base}, settle the picks again, then re-run; nothing was recorded` };
  }
  const held = picksHeld(root, { branch, base, tip: at.sha, picks });
  if (held.ok === false) return held;
  return { ok: true, picked: picks.length, tip: at.sha };
}


// D-36: every pick the landing recorded is named by a `(cherry picked from commit <id>)` line of a commit on the branch, in the landing's order. Patches and trees differ where a conflict was settled by hand, so neither is compared.
function picksHeld(root, { branch, base, tip, picks }) {
  const log = merging(root, ['log', '-z', '--reverse', '--format=%H %P%n%B', `${base}..${tip}`, '--']);
  if (!log.ok) return mergeFailed('read the commits on the landing branch', log.timedOut);
  const commits = log.stdout.split('\0').filter(Boolean);
  const named = commits.map((m) => [...m.matchAll(/^\(cherry picked from commit ([0-9a-f]{40,64})\)$/gm)].map((x) => x[1]));
  const at = picks.map((p) => named.findIndex((ids) => ids.includes(p.sha)));
  const missing = picks.filter((_, i) => at[i] < 0);
  const there = at.filter((i) => i >= 0);
  const inOrder = there.every((i, k) => k === 0 || i > there[k - 1]);
  if (!missing.length && inOrder) {
    const extra = commits.filter((m, i) => !at.includes(i) || m.split('\n', 1)[0].split(' ').length !== 2);
    if (!extra.length) return { ok: true };
    return { ok: false, reason: 'extra-commit', detail: `${branch} holds commits outside the picks: ${extra.map((m) => m.split(' ', 1)[0]).join(', ')}`,
      hint: 'save the extra work and replay only the recorded picks, one commit each, then re-run' };
  }
  const id = (p) => `${p.sha.slice(0, 10)} (${p.story})`;
  const lack = missing.length ? `${branch} lacks ${missing.length === 1 ? 'a pick' : `${missing.length} picks`} the landing recorded: ${missing.map(id).join(', ')}` : '';
  const order = inOrder ? '' : `${lack ? '; and the picks it holds' : `${branch}'s picks`} are not in the landing's order`;
  return { ok: false, reason: 'picks-missing', detail: `${lack}${order}, and a pick counts only when its commit's message names it with a (cherry picked from commit ...) line`,
    hint: inOrder ? `replay what is missing on ${branch} with git cherry-pick -x, in the landing's order, then re-run; nothing was recorded`
      : `with HEAD on ${branch}, run git reset --hard ${base}, replay every pick with git cherry-pick -x in the landing's order, then re-run; nothing was recorded` };
}

/**
 * The commits a landing branch holds past `base` up to `tip`, on its first-parent line, each with the originals it is the copy of (D-15): a commit that names originals in `(cherry picked from commit <id>)` lines, as a pick settled by hand does,
 * when every one of the landing's `picks` is named so; else the one pick that sits at its position, for older automatic picks without a source line, when the counts agree. A branch that is neither gives no copy.
 * Nothing is written. @param {string} root @param {{base: string, tip: string, picks: string[]}} what
 */
export function landedCopies(root, { base, tip, picks }) {
  const log = merging(root, ['log', '-z', '--reverse', '--first-parent', '--no-merges', '--format=%H%n%B', `${base}..${tip}`, '--']);
  if (!log.ok) return mergeFailed('read the commits on the landing branch', log.timedOut);
  const commits = log.stdout.split('\0').filter((m) => m !== '').map((m) => ({ sha: m.slice(0, m.indexOf('\n')),
    names: [...m.matchAll(/^\(cherry picked from commit ([0-9a-f]{40,64})\)$/gm)].map((x) => x[1]).filter((id) => picks.includes(id)) }));
  if (picks.every((p) => commits.some((c) => c.names.includes(p)))) return { ok: /** @type {const} */ (true), copies: commits.map((c) => ({ copy: c.sha, originals: c.names })) };
  if (commits.length === picks.length) return { ok: /** @type {const} */ (true), copies: commits.map((c, i) => ({ copy: c.sha, originals: [picks[i]] })) };
  return { ok: /** @type {const} */ (true), copies: [] };
}

/** The suite's own bound: nine minutes, under the host's ten-minute hold on one Bash step. */
const SUITE_TIMEOUT_MS = 540000;
/** What a suite gets between the first signal and the SIGKILL. */
const SUITE_GRACE_MS = 5000;
/** How much of what a suite printed the file keeps: its tail, which is where a failure shows. A suite stuck printing can't fill the disk. */
const SUITE_KEEP_BYTES = 256 * 1024;
/** How long the call waits, after the command exits, for its output pipes to close before it answers anyway. */
const SUITE_DRAIN_MS = 1000;

/**
 * What ends everything the suite's shell started, for a platform: Windows has no process group to signal and a signal there ends only the one process, so it takes
 * `taskkill` over the shell's tree, which it walks by each process's parent id, so a worker whose parent already exited is no longer in it and isn't ended; elsewhere the
 * shell leads a group of its own and the signal goes to the group (a negative id), which every process in it is.
 * @param {string} platform @param {number} pid @param {NodeJS.Signals} sig
 * @returns {{command: string, args: string[]} | {pid: number, signal: NodeJS.Signals}}
 */
export function treeEnd(platform, pid, sig) {
  return platform === 'win32' ? { command: 'taskkill', args: ['/pid', String(pid), '/T', '/F'] } : { pid: -pid, signal: sig };
}

/**
 * Runs the project's test command through the platform's shell at the top of the repository, in a process group of its own. At the bound the whole
 * group gets SIGTERM, and after the grace the whole group gets SIGKILL, so a runner or a worker that ignores the first can't hold the call or go on
 * writing once it answered. On Windows that holds for the shell's tree as `taskkill /T /F` walks it (see treeEnd), not for a worker detached from it: the call still answers. Its stdout and stderr are read through pipes, so no buffer limit can kill a loud suite, and only the last
 * SUITE_KEEP_BYTES of them are held and written to the file `out` names, which each run starts again. Nothing reaches this call's stdout.
 * @param {string} root @param {string} command @param {string} out
 * @returns {Promise<{ran: false, detail: string} | {ran: true, killed: boolean, code: number | null, signal: string | null, bound: number}>}
 */
export function runSuite(root, command, out) {
  const { bound, grace } = suiteBounds(SUITE_TIMEOUT_MS, SUITE_GRACE_MS);
  return new Promise((done) => {
    let child;
    let fd = -1;
    try {
      // never through a link: the file is the call's own, and a link there would send the output somewhere else
      fd = openSync(out, constants.O_WRONLY | constants.O_CREAT | constants.O_TRUNC | (constants.O_NOFOLLOW ?? 0), 0o600);
      child = spawn(command, { cwd: root, shell: true, detached: true, stdio: ['ignore', 'pipe', 'pipe'] });
    } catch (e) {
      if (fd >= 0) closeSync(fd);
      return done({ ran: false, detail: e instanceof Error ? e.message : String(e) });
    }
    /** @type {Buffer[]} */
    let kept = [];
    let size = 0;
    const keep = (/** @type {Buffer} */ chunk) => {
      kept.push(chunk);
      size += chunk.length;
      // drop whole chunks from the front while the rest still holds the limit
      while (kept.length > 1 && size - kept[0].length >= SUITE_KEEP_BYTES) size -= /** @type {Buffer} */ (kept.shift()).length;
    };
    child.stdout.on('data', keep);
    child.stderr.on('data', keep);
    const flush = () => {
      child.stdout?.destroy();
      child.stderr?.destroy();
      try {
        const tail = Buffer.concat(kept).subarray(-SUITE_KEEP_BYTES);
        for (let at = 0; at < tail.length;) at += writeSync(fd, tail, at);
      } catch { /* the file stays as far as it got */ }
      kept = [];
      closeSync(fd);
    };
    let killed = false;
    let over = false;
    /** @type {ReturnType<typeof setTimeout>[]} */
    const timers = [];
    const group = (/** @type {NodeJS.Signals} */ sig) => {
      const how = treeEnd(process.platform, Number(child.pid), sig);
      try {
        if ('command' in how) spawnSync(how.command, how.args, { stdio: 'ignore', timeout: CHILD_TIMEOUT_MS, windowsHide: true });
        else process.kill(how.pid, how.signal);
      } catch { /* the tree is gone */ }
    };
    const end = (/** @type {number | null} */ code, /** @type {string | null} */ signal) => {
      if (over) return;
      over = true;
      for (const t of timers) clearTimeout(t);
      flush();
      done({ ran: true, killed, code, signal, bound });
    };
    child.once('error', (e) => { if (!over) { over = true; for (const t of timers) clearTimeout(t); flush(); done({ ran: false, detail: e.message }); } });
    child.once('exit', (code, signal) => {
      if (killed) return;
      // the pipes may still hold the command's last lines, so the answer waits for them, and not for a worker that kept them open
      child.once('close', () => end(code, signal));
      timers.push(setTimeout(() => end(code, signal), SUITE_DRAIN_MS));
    });
    timers.push(setTimeout(() => {
      killed = true;
      group('SIGTERM');
      // the leader may have gone on the first signal while a worker kept it, so the group gets the kill whatever has exited
      timers.push(setTimeout(() => { group('SIGKILL'); timers.push(setTimeout(() => end(null, 'SIGKILL'), 500)); }, grace));
    }, bound));
  });
}
