#!/usr/bin/env node
// @ts-check
// publish and reap run git, open and merge run the forge CLI, and authorized reports the opt-in.
// a subprocess push, open or merge, not a Bash call, so git-guard never asks on an unattended close
// an empty or valueless --dir refuses instead of acting on the cwd
// publish needs git.auto_close true in both the repo and user-global config; either half alone authorizes nothing
// reap skips an absent branch (ok:true) so a close stays idempotent
'use strict';

import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { isAcceptedTestScope, mergeLayers } from './lib/config-merge.mjs';
import { withPolicyCommit } from './planning/testing-policy.mjs';
import { isBranchName } from './lib/config-value.mjs';
import { tagSafeVersion } from './lib/agile-paths.mjs';
import { releaseTag } from './lib/release-decision.mjs';
// both layers, never the merged value: each half is a raw read that fails closed
import { autoCloseLayers } from './lib/repo-auto-close.mjs';
import { emit } from './lib/seam-io.mjs';
import { authorizationDetail, decidePublish, decideReap, decideRequest, openRequest, requestList, tornLayerRefusal } from './lib/publish-decision.mjs';
import { resolveProtectedBranches } from './lib/protected-branches.mjs';
// requireFlag raises the refusal the catch at the foot renders; --dir refuses when empty so it can't default to the cwd
import { CONTRACTS, rowReader } from './lib/arg-contract.mjs';
// a failed read degrades to '', which decidePublish sees as no branch and refuses
import { readCurrentBranch } from './lib/git-head.mjs';
import { redactUrl, redactAndCap } from './lib/redact-url.mjs';

/** The configured remotes of the repo at `dir` (`git remote`), or [] on failure. */
function readRemotes(dir) {
  try {
    return execFileSync('git', ['-C', dir, 'remote'],
      { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] })
      .split('\n').map((s) => s.trim()).filter(Boolean);
  } catch { return []; }
}

/** The protected-branch list for the repo at `dir`, plus the merge's `warnings` and `tornLayers`.
 *
 * A torn layer means the protected list ran as the default ["main","master"], so both mutating arms refuse on it.
 * Only `tornLayers` counts, not every warning, or each new diagnostic would stop a land.
 *
 * It also returns the merged `git.auto_close`, because a second merge call here would move a count self-verify pins.
 * That value decides nothing: `authorized` reports it as `requested` and the both-layer read is the verdict. */
function readProtectedBranches(dir) {
  const { config, warnings, tornLayers, policy } = mergeLayers(join(dir, '.planning', 'config.json'));
  const git = config.git || {};
  const branches = resolveProtectedBranches(git);
  // a policy file that is there but isn't a JSON object is no "none accepted": the arms that need the policy stop on it
  return { branches, autoCloseRequested: git.auto_close === true, warnings, tornLayers,
    base: git.base_branch || branches[0] || 'main', cleanup: git.on_land_cleanup !== false,
    policy: isAcceptedTestScope(config.testing?.scope), policyDamage: policy?.damage ?? null };
}

function run(dir, program, args) {
  return execFileSync(program, args, { cwd: dir, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
}

const git = (dir, ...args) => run(dir, 'git', args);
const remoteTip = (dir, ref) => git(dir, 'ls-remote', 'origin', ref).split(/\s/)[0];

function holds(dir, head, commit) {
  try { git(dir, 'merge-base', '--is-ancestor', commit, head); return true; }
  catch { return false; }
}

function committedPolicy(dir, sha) {
  return withPolicyCommit(dir, sha, ({ config }) => {
    if (config.tornLayers.length || config.invalidScope !== null) throw new Error('cannot read the committed testing policy');
    return config.accepted;
  });
}

function release(dir, baseArg, version) {
  const settings = readProtectedBranches(dir);
  const { warnings, branches, autoCloseRequested } = settings;
  const base = baseArg || settings.base;
  const refuse = (reason, detail) => emit({ ok: false, reason, detail, warnings,
    hint: 'resolve the reported release or remote conflict before publishing the commit or tag' });
  if (settings.tornLayers.length) return refuse('config-parse-failed', warnings.join(', '));
  if (settings.policyDamage) return refuse('config-parse-failed', settings.policyDamage);
  if (!isBranchName(base) || !tagSafeVersion(version)) return refuse('bad-release', 'name the release version and its local base branch');
  if (!readRemotes(dir).includes('origin')) return emit({ ok: true, action: 'local', remote: null, base,
    reason: 'no origin remote is configured, so the release stays local', warnings });
  try {
    const main = `refs/heads/${base}`;
    const tags = git(dir, 'tag', '--list').split('\n');
    const workflows = git(dir, 'ls-tree', '-r', '--name-only', main, '--', '.github/workflows').split('\n')
      .filter((f) => /\.ya?ml$/.test(f)).map((f) => git(dir, 'show', `${main}:${f}`));
    const tag = releaseTag(version, tags, workflows);
    const source = tags.includes(tag) ? tag : version;
    if (!tags.includes(source)) return refuse('missing-tag', `finish /cad-release to create ${tag} before publishing`);
    const sha = git(dir, 'rev-parse', '--verify', `refs/tags/${source}^{commit}`);
    if (!holds(dir, main, sha)) return refuse('not-on-base', `${source} is not on ${base}`);
    const info = { base, sha, tag, source, remote: 'origin', warnings };
    const tip = remoteTip(dir, main);
    if (tip && holds(dir, tip, sha)) {
      const target = `refs/tags/${tag}`;
      const there = remoteTip(dir, target);
      if (there && (remoteTip(dir, target + '^{}') || there) !== sha) return refuse('tag-conflict', `origin already has a different ${tag}`);
      return emit({ ok: true, ...info, action: there ? 'published' : 'tag',
        ...(there ? {} : { refspec: `refs/tags/${source}:${target}` }) });
    }
    const policy = committedPolicy(dir, sha);
    const because = policy || settings.policy ? 'testing-policy' : autoCloseRequested ? 'auto-close' : branches.includes(base) ? 'protected' : null;
    if (because) {
      const branch = `cadence/publish-${tag.replaceAll('+', '-')}`;
      if (branches.includes(branch) || (branchExists(dir, branch) && git(dir, 'rev-parse', `refs/heads/${branch}`) !== sha)) {
        return refuse('branch-conflict', `${branch} is protected or points to another commit`);
      }
      // a protected base can still be pushed when the user says so, a policy's or an unattended close's can't
      return emit({ ok: true, ...info, action: 'request', because, branch, exists: branchExists(dir, branch),
        ...(because === 'protected' ? { refspec: `${sha}:${main}` } : {}) });
    }
    return emit({ ok: true, ...info, action: 'push', refspec: `${sha}:${main}` });
  } catch (e) { return refuse('release-failed', redactAndCap(e.message)); }
}

/** Does `refs/heads/<branch>` exist? Always probed with the `refs/heads/` prefix, so a name can't pass as an option. */
function branchExists(dir, branch) {
  if (typeof branch !== 'string' || !branch) return false; // decideReap refuses first
  try {
    execFileSync('git', ['-C', dir, 'rev-parse', '--verify', '--quiet', `refs/heads/${branch}`],
      { encoding: 'utf8', stdio: ['ignore', 'ignore', 'ignore'] });
    return true;
  } catch { return false; }
}

/** The next step per gate, keyed by arm then reason, since `no-branch` means different things on publish and reap. */
const GATE_HINTS = Object.freeze({
  publish: Object.freeze({
    'auto-close-off': 'the unattended close needs `git.auto_close` true in BOTH this repository\'s `.planning/config.json` and the user-global config - the detail names which file to fix - or push by hand',
    'no-branch': 'check out a branch first - a detached HEAD names nothing to publish',
    'bad-branch': 'rename the branch to plain characters (no leading `-`, no `:`, no shell metacharacters) and re-run',
    'protected-branch': 'publish the integration branch instead, or take this name off `git.protected_branches` if it was never meant to be protected',
    'bad-remote': 'pass --remote a bare remote NAME, never a URL or a path',
    'remote-not-configured': 'run `git remote` and pass --remote one of the names it lists',
  }),
  reap: Object.freeze({
    'no-branch': 'pass --branch the name of the branch to delete',
    'bad-branch': 'this seam only deletes plainly-named branches (no leading `-`, no `:`, no shell metacharacters) - delete this one by hand if the name is really what you want',
    'protected-branch': 'this repository protects that branch: take the name off `git.protected_branches` if it was never meant to be protected, or delete it by hand',
    'current-branch': 'switch to another branch first - this one cannot be deleted while it is checked out',
  }),
  request: Object.freeze({
    'auto-close-off': 'the unattended land needs `git.auto_close` true in BOTH this repository\'s `.planning/config.json` and the user-global config - the detail names which file to fix - or open and merge the request by hand',
    'bad-forge': 'pass --forge github, gitlab or forgejo, the host the remote is on',
    'no-branch': 'check out the branch the request is for - a detached HEAD names no request',
    'bad-branch': 'rename the branch to plain characters (no leading `-`, no `:`, no shell metacharacters) and re-run',
    'protected-branch': 'check out the integration branch - a request from a protected branch is never opened or merged unattended',
    'bad-base': 'pass --base the plainly-named branch the request merges into',
    'bad-sha': 'pass --sha only on GitHub, as the 7 to 40 hex characters `git rev-parse` printed for the head',
    'bad-index': 'pass --index on Forgejo alone, the request number `open` printed',
  }),
});

/** @param {'publish'|'reap'|'request'} arm @param {string} reason */
const gateHint = (arm, reason) => (GATE_HINTS[arm] || {})[reason]
  || 'the reason names the gate that stopped this - put the repository into a state that gate accepts, then re-run';

/**
 * The refusal for a torn config layer: the protected list ran as the default, so what it guards must not run.
 * `where` is the branch (and remote) the caller names; `idle` says what stays undone, in the hint's closing clause.
 * @param {{branch: any, remote?: any}} where @param {string} detail @param {any} warnings @param {string} idle
 */
function refuseTorn(where, detail, warnings, idle) {
  emit({ ok: false, reason: 'config-parse-failed', ...where, detail,
    hint: `repair the config layer the detail names so the protected-branch list can be read, then re-run - ${idle} while that list is unprovable`,
    warnings });
}

function publish(dir, remote) {
  const currentBranch = readCurrentBranch(dir);
  const configuredRemotes = readRemotes(dir);
  const autoClose = autoCloseLayers(dir);
  const { branches: protectedBranches, warnings, tornLayers } = readProtectedBranches(dir);

  // checked before decidePublish: a torn layer makes gate 1 report a parse failure as a missing opt-in
  const tornPublish = tornLayerRefusal({ warnings, tornLayers });
  if (tornPublish) {
    refuseTorn({ branch: currentBranch, remote }, tornPublish, warnings, 'nothing is pushed');
    return;
  }

  const decision = decidePublish({ autoClose, currentBranch, protectedBranches, remote, configuredRemotes });
  if (decision.action !== 'publish') {
    // detail is undefined on every gate but auto-close, and JSON drops undefined
    emit({ ok: false, reason: decision.reason, branch: decision.branch, remote: decision.remote,
      detail: decision.detail, hint: gateHint('publish', decision.reason), warnings });
    return;
  }

  try {
    execFileSync('git', ['-C', dir, ...decision.argv],
      { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
    emit({ ok: true, action: 'published', branch: decision.branch, remote: decision.remote, warnings });
  } catch (e) {
    // git's stderr can carry the remote URL with userinfo, so redact and cap before it reaches an envelope
    emit({ ok: false, reason: 'push-failed',
      detail: redactAndCap(e && e.message ? e.message : String(e)),
      hint: 'git itself refused: pull and rebase if it names a non-fast-forward, or fix the credentials for this remote, then re-run',
      warnings });
  }
}

function reap(dir, branch, baseArg) {
  const { branches: protectedBranches, warnings, tornLayers, cleanup, base } = readProtectedBranches(dir);
  const decision = decideReap({
    branch,
    currentBranch: readCurrentBranch(dir),
    protectedBranches,
    exists: branchExists(dir, branch),
  });
  if (decision.action === 'skip') {
    // A retry may find a branch already removed by a previous cleanup.
    emit({ ok: true, action: 'already-absent', branch: decision.branch, warnings });
    return;
  }
  if (decision.action !== 'reap') {
    emit({ ok: false, reason: decision.reason, branch: decision.branch,
      hint: gateHint('reap', decision.reason), warnings });
    return;
  }

  // sited at the mutation so other refusals keep their reason and an already-absent skip stays ok:true
  const tornReap = tornLayerRefusal({ warnings, tornLayers });
  if (tornReap) {
    refuseTorn({ branch: decision.branch }, tornReap, warnings, 'no branch is deleted');
    return;
  }
  if (!cleanup) return emit({ ok: true, action: 'skip', reason: 'git.on_land_cleanup is off', branch, warnings });
  const target = baseArg || base;
  if (!isBranchName(target) || readCurrentBranch(dir) !== target || !holds(dir, `refs/heads/${target}`, `refs/heads/${branch}`)) {
    return emit({ ok: false, reason: 'not-merged', branch, warnings,
      hint: `check out and update ${target} before reaping a merged branch` });
  }

  // execve with a literal 'git' and an array, the name validated and behind `--`, so the branch never becomes shell
  try {
    execFileSync('git', ['-C', dir, ...decision.argv],
      { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
    emit({ ok: true, action: 'reaped', branch: decision.branch, warnings });
  } catch (e) {
    emit({ ok: false, reason: 'reap-failed', branch: decision.branch,
      detail: redactUrl(e && e.message ? e.message : String(e)),
      hint: 'git itself refused the delete - an unmerged branch is the usual cause, so confirm it merged before deleting it by hand',
      warnings });
  }
}

/** Did both config layers authorize an unattended publish or merge? Same pure core as publish's gate 1, so no drift.
 *
 * It runs no git, and skips `tornLayerRefusal` because nothing mutates; a torn layer already reads auto-close-off. */
function authorized(dir) {
  const { autoCloseRequested, warnings } = readProtectedBranches(dir);
  const detail = authorizationDetail(autoCloseLayers(dir));
  if (detail === null) {
    emit({ ok: true, action: 'repo-authorized', requested: autoCloseRequested, warnings });
    return;
  }
  emit({ ok: false, reason: 'auto-close-off', requested: autoCloseRequested, detail,
    hint: gateHint('publish', 'auto-close-off'), warnings });
}

/** Open or merge the current branch's request with the forge's own CLI, under publish's opt-in and branch gates.
 *
 * The CLI runs in `dir` by argument vector, so the hook sees no Bash call. Its output can carry a URL, so it's redacted. */
function request(op, dir, flags) {
  const currentBranch = readCurrentBranch(dir);
  const settings = readProtectedBranches(dir);
  const { branches: protectedBranches, warnings, tornLayers } = settings;
  // checked first for publish's reason: a torn layer would read as a missing opt-in at gate 1
  const torn = tornLayerRefusal({ warnings, tornLayers });
  if (torn) {
    refuseTorn({ branch: currentBranch }, torn, warnings, op === 'open' ? 'no request is opened' : 'nothing is merged');
    return;
  }
  const decision = decideRequest({ op, autoClose: autoCloseLayers(dir), currentBranch, protectedBranches, ...flags });
  if (decision.action !== 'run') {
    emit({ ok: false, reason: decision.reason, branch: decision.branch, detail: decision.detail,
      hint: gateHint('request', decision.reason), warnings });
    return;
  }
  const branch = currentBranch;
  const base = flags.base ?? settings.base;
  const program = decision.program;
  const refuse = (reason, detail) => emit({ ok: false, reason, detail, branch, base, warnings,
    hint: 'verify the source, target and CI result on the forge before retrying' });
  if (!isBranchName(base) || base === branch) return refuse('bad-base', 'name a different target branch');
  if (!readRemotes(dir).includes('origin')) return refuse('remote-not-configured', 'no origin remote is configured');
  try {
    const ref = `refs/heads/${branch}`;
    const sha = git(dir, 'rev-parse', '--verify', ref);
    if (flags.sha && !sha.startsWith(flags.sha)) return refuse('head-mismatch', 'the checked commit is not the local branch tip');
    if (op === 'merge') {
      if (settings.policyDamage) return refuse('config-parse-failed', settings.policyDamage);
      const accepted = committedPolicy(dir, sha);
      if ((accepted || settings.policy) && (program !== 'gh' || !flags.sha)) {
        return refuse('ci-unavailable', program === 'gh' ? 'pass --sha for the commit that passed the required CI jobs'
          : `the testing policy requires passing CI jobs, but Cadence cannot read CI results on ${flags.forge}`);
      }
    }
    const tip = remoteTip(dir, ref);
    const pushed = tip !== sha;
    if (pushed) {
      if (tip && !holds(dir, sha, tip)) return refuse('remote-diverged', 'the remote is ahead or has diverged, so the branch was not pushed');
      git(dir, 'push', '--', 'origin', `${sha}:${ref}`);
    }
    const read = () => openRequest(run(dir, program, requestList(program, branch)), branch);
    let request = read();
    let output = '';
    const created = !request && op === 'open';
    if (created) {
      output = run(dir, program, decision.argv);
      request = read();
    }
    if (!request) return refuse('no-open-request', 'the forge did not confirm an open request for this branch');
    const { index } = request;
    if (flags.index && index !== flags.index) return refuse('index-mismatch', 'the request number does not match this branch');
    if (request.base !== base) return refuse('target-mismatch', `request ${index} does not target ${base}`);
    const head = request.head || (program === 'tea' && remoteTip(dir, `refs/pull/${index}/head`));
    if (head !== sha) return refuse('head-mismatch', `request ${index} does not name the local commit ${sha}`);
    if (op === 'merge') {
      const args = program === 'tea' ? decision.argv : [...decision.argv.slice(0, 2), index, ...decision.argv.slice(3)];
      if (program === 'gh') {
        if (flags.sha) args.pop();
        else args.push('--match-head-commit');
        args.push(sha);
      }
      if (program === 'glab') args.push('--sha', sha);
      output = run(dir, program, args);
    }
    emit({ ok: true, action: op === 'merge' ? 'merged' : created ? 'opened' : 'reused',
      forge: flags.forge, branch, base, sha, index, pushed, output: redactAndCap(output || request.url), warnings });
  } catch (e) {
    emit({ ok: false, reason: `${op}-failed`, branch: decision.branch,
      detail: redactAndCap(e && e.message ? e.message : String(e)),
      hint: op === 'open'
        ? 'the forge CLI refused: check it is installed and signed in, then re-run'
        : 'the merge did not land: the detail says why (checks pending, not mergeable, protected) - nothing is reaped',
      warnings });
  }
}


const argv = process.argv.slice(2);
const cmd = argv[0];
/** This script's declared rows. A subcommand's own row wins over the `'*'` row, where flags every arm takes live. */
const ROWS = CONTRACTS['git-publish.mjs'];
/** One flag of `sub`, read through its declared row. The row owns the rule; this just adapts our argv. */
const arg = rowReader(argv, ROWS);

try {
  // --dir refuses when empty, valueless or flag-shaped; --remote and --branch fall back (origin, and reap's no-branch)
  if (cmd === 'publish') {
    publish(arg('publish', '--dir') || process.cwd(), arg('publish', '--remote') || 'origin');
  } else if (cmd === 'reap') {
    reap(arg('reap', '--dir') || process.cwd(), arg('reap', '--branch'), arg('reap', '--base'));
  } else if (cmd === 'release') {
    release(arg('release', '--dir') || process.cwd(), arg('release', '--base'), arg('release', '--version'));
  } else if (cmd === 'authorized') {
    authorized(arg('authorized', '--dir') || process.cwd());
  } else if (cmd === 'open') {
    request('open', arg('open', '--dir') || process.cwd(),
      { forge: arg('open', '--forge'), base: arg('open', '--base') });
  } else if (cmd === 'merge') {
    request('merge', arg('merge', '--dir') || process.cwd(),
      { forge: arg('merge', '--forge'), base: arg('merge', '--base'), sha: arg('merge', '--sha'), index: arg('merge', '--index') });
  } else {
    emit({ ok: false, reason: 'usage',
      detail: 'subcommands: publish [--dir <path>] [--remote <name>] | reap [--dir <path>] --branch <name> [--base <branch>]'
        + ' | authorized [--dir <path>] | open [--dir <path>] --forge <github|gitlab|forgejo> --base <branch>'
        + ' | merge [--dir <path>] --forge <github|gitlab|forgejo> [--base <branch>] [--sha <head>] [--index <n>]'
        + ' | release [--dir <path>] --version <version> [--base <branch>]' });
  }
} catch (e) {
  // a refusal carries no message, so without this a valueless --dir surfaces as internal "[object Object]"
  if (e && e.seam) emit({ ok: false, reason: e.seam, detail: e.detail,
    hint: 'the detail names the flag that refused - give it a value of the kind that flag takes and re-run the command' });
  else emit({ ok: false, reason: 'internal', detail: redactUrl(e && e.message ? e.message : String(e)) });
}
