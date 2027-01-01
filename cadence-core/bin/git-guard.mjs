#!/usr/bin/env node
// @ts-check
// PreToolUse hook: asks before a Bash call pushes to a protected branch, or opens or merges a pull or merge request
// on bypass it never asks. A commit or a merge is the user's own business: it stays on their machine and can be undone
// acts only inside a Cadence project and stays silent elsewhere. A .planning/ folder in the repository settles that,
// and without one Cadence's program does; a push it knows no project for still takes a .planning/ above the
// repository, and a request takes one above a submodule or linked worktree without asking
// the program also says what the git settings are in the folder, for a .planning/ folder too. A repository inside
// a project goes by that project's
// when the program can't say, a push or a request asks and says why
// git push asks when it can reach a protected branch or the rail can't rule that out
// a pull or merge request opened or merged with gh, glab or tea always asks
// git.guard_bypass turns the push rail off; the request rail stays
// an internal error exits 0, so a broken guard can't block work
'use strict';

import { existsSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { forgeRequests, gitInvocations, planningRoot } from './lib/git-segments.mjs';

// the rails' modules load only when the command pushes, or opens or merges a request, since this hook runs on every
// Bash call
let readCurrentBranch, readPushConfig, spawnSync, fileURLToPath, programPath;

// push options taking a separate argument, skipped with it so the remote and the refspecs read right
const PUSH_OPT_WITH_ARG = new Set(['-o', '--push-option', '--receive-pack', '--exec', '--repo']);
// git takes any unambiguous prefix of a long option, so --mirr is --mirror
const EVERY_BRANCH = ['--all', '--branches', '--mirror'];
// a word no quoting, expansion or globbing can change, so what the rail reads is what git gets
const PLAIN_WORD = /^[A-Za-z0-9._/:+=@,-]+$/;
// git verbs that can run before a push in one command without moving its branch, its repository or its config
const SAFE_BEFORE = new Set(['add', 'commit', 'status', 'diff', 'log', 'show', 'tag', 'fetch', 'pull']);
/**
 * What a push can reach, read off its own plain words. Wrong costs a prompt, never a bypass, so what it can't read
 * asks. `fromConfig` is whether git config picks a destination: no refspec, or one with no `:dst`.
 * @param {string[]} args the words after `push`
 * @param {string} branch the branch checked out where the push runs
 * @param {string[]} protectedBranches
 * @returns {{reach: string | null, fromConfig: boolean}} reach says what protected ref it can land on, or null
 */
function pushTarget(args, branch, protectedBranches) {
  const opts = args.map((w) => w.split('=')[0]).filter((o) => o.length > 2);
  if (opts.some((o) => EVERY_BRANCH.some((e) => e.startsWith(o)))) {
    return { reach: 'can reach every branch, the protected ones included', fromConfig: false };
  }
  const operands = [];
  for (let i = 0; i < args.length; i++) {
    if (PUSH_OPT_WITH_ARG.has(args[i])) { i++; continue; }
    if (!args[i].startsWith('-')) operands.push(args[i]);
  }
  // the first operand is the remote; with no refspec git pushes the branch checked out, and --tags pushes only tags
  const refspecs = operands.slice(1);
  if (!refspecs.length) {
    if (args.includes('--tags')) return { reach: null, fromConfig: false };
    const reach = protectedBranches.includes(branch) ? `can reach protected branch "${branch}" (git.protected_branches)` : null;
    return { reach, fromConfig: true };
  }
  let fromConfig = false;
  for (const spec of refspecs) {
    const parts = spec.replace(/^\+/, '').split(':');
    // git reads heads/main and refs/heads/main as main, and @ as HEAD
    const name = (parts[1] || parts[0]).replace(/^(refs\/)?heads\//, '');
    if (parts.length > 2 || !name) {
      return { reach: `names a refspec the hook can't read (${spec}), so it may reach a protected branch`, fromConfig };
    }
    if (parts.length === 1) fromConfig = true;
    const reached = name === 'HEAD' || name === '@' ? branch : name;
    if (protectedBranches.includes(reached)) {
      return { reach: `can reach protected branch "${reached}" (git.protected_branches)`, fromConfig };
    }
  }
  return { reach: null, fromConfig };
}

/**
 * The git config that can land a push somewhere its words don't name, or null. push.default simple, current and
 * nothing keep a branch's own name; the rest, any remote.<name>.push and a remote.<name>.mirror can send it to main.
 * @param {string[] | null} lines readPushConfig's answer
 * @returns {string | null}
 */
function configRedirect(lines) {
  if (lines === null) return 'git config the rail could not read';
  let pushDefault = '';
  for (const line of lines) {
    const [key, value = ''] = line.split(/ (.*)/s);
    if (key.endsWith('.push') || key.endsWith('.mirror')) return key;
    pushDefault = value; // the last scope git lists is the one in force
  }
  return pushDefault && !['simple', 'current', 'nothing'].includes(pushDefault) ? `push.default=${pushDefault}` : null;
}

/**
 * What counts in the folder a command is about, as the program says it.
 * @typedef {{protectedBranches: string[], bypass: boolean}} Settings
 */

// without a word from here, Claude Code's own permission flow decides
function ask(reason) {
  const hookSpecificOutput = { hookEventName: 'PreToolUse', permissionDecision: 'ask', permissionDecisionReason: reason };
  process.stdout.write(JSON.stringify({ hookSpecificOutput }) + '\n');
}

const has = (dir, name) => existsSync(join(dir, name));

/** For a push the program knows no project for: only .planning counts, so no .git stops the climb. */
const hasPastGit = (dir, name) => name === '.planning' && has(dir, name);

/** The request rail's probe: .git counts only as a directory; a worktree's or submodule's is a file, so climb on. A
 * request asks whichever project it's in, so the outer one will do. */
const hasForRequest = (dir, name) => {
  if (name !== '.git') return has(dir, name);
  try { return statSync(join(dir, name)).isDirectory(); } catch { return false; }
};

// all the starts in one run share this, because Claude Code drops the hook at the 10 seconds in hooks.json and the
// command then goes on without a question
let timeLeft = 5000;
const answers = new Map();

/**
 * What the program knows about a folder: the settings that count there, and whether it's in a project it knows.
 * @typedef {{kind: 'known', isInProject: boolean, isOwnRepository: boolean, settings: Settings}} Known
 * @typedef {{kind: 'unknown', why: string}} Unknown
 */

/**
 * Ask it once a run.
 * @param {string} folder
 * @returns {Known | Unknown}
 */
function askProgram(folder) {
  if (!answers.has(folder)) answers.set(folder, startProgram(folder));
  return answers.get(folder);
}

// it never throws: main swallows a throw, and the push would go through
/** @param {string} folder @returns {Known | Unknown} */
function startProgram(folder) {
  const unknown = (why) => ({ kind: /** @type {const} */ ('unknown'), why });
  try {
    const database = join(dirname(fileURLToPath(import.meta.url)), '..', '..', 'database');
    const exe = `cadence-database${process.platform === 'win32' ? '.exe' : ''}`;
    const program = programPath(join(database, 'target', 'release', exe));
    const began = Date.now();
    // never below 1, since 0 would mean no limit at all
    const run = spawnSync(program, ['project', folder],
      { encoding: 'utf8', timeout: Math.max(1, timeLeft), killSignal: 'SIGKILL' });
    timeLeft -= Date.now() - began;
    if (run.error) {
      const { code, message } = /** @type {NodeJS.ErrnoException} */ (run.error);
      if (code === 'ENOENT') return unknown(`${program} isn't there, so run cargo build --release in ${database}`);
      return unknown(code === 'ETIMEDOUT' ? 'the program took longer than 5 seconds' : message);
    }
    let answer;
    try { answer = JSON.parse(run.stdout); } catch { /* not an answer, so standard error says why */ }
    if (answer?.ok === false && typeof answer.detail === 'string') return unknown(answer.detail);
    return known(answer) ?? unknown(run.stderr.trim() || 'the program gave no answer');
  } catch (e) {
    return unknown(/** @type {Error} */ (e).message);
  }
}

/** The program's answer, read, or null when a part of it is missing. @param {any} answer @returns {Known | null} */
function known(answer) {
  if (answer?.ok !== true) return null;
  const { project, protected_branches: protectedBranches, guard_bypass: bypass } = answer;
  const isWhole = Array.isArray(protectedBranches) && typeof bypass === 'boolean' && (project === null || typeof project?.is_own_repository === 'boolean');
  return isWhole
    ? { kind: 'known', isInProject: project !== null, isOwnRepository: project?.is_own_repository === true,
      settings: { protectedBranches, bypass } }
    : null;
}

/**
 * Whether a folder is in a project, for a push or for a request, and the settings that count there.
 * @param {string} folder
 * @param {'push'|'request'} kind
 * @returns {{kind: 'project', settings: Settings} | {kind: 'none'} | (Unknown & {isPlanned: boolean})}
 */
function projectFor(folder, kind) {
  const isPlanned = planningRoot(folder, has) !== null;
  const found = askProgram(folder);
  if (found.kind === 'unknown') return { ...found, isPlanned };
  // in a repository inside the project, only a push is the project's business
  const isKnown = found.isInProject && (kind === 'push' || found.isOwnRepository);
  const isBelow = () => kind === 'push' && planningRoot(folder, hasPastGit) !== null;
  return isPlanned || isKnown || isBelow() ? { kind: 'project', settings: found.settings } : { kind: 'none' };
}

// why a push asks, or null, in the repository a plain -C names or the session directory; the bypass turns it off
// it stays quiet only when what it read is what git will run, so the shell, an earlier command or a global option
// that could change where the push lands makes it ask
function pushFor({ dirs, opts, args, at }, calls, cwd) {
  const plainDirs = dirs.every((d) => PLAIN_WORD.test(d));
  const target = plainDirs ? dirs.reduce((dir, d) => resolve(dir, d), cwd) : cwd;
  const project = projectFor(target, 'push');
  const publishing = 'Of Cadence, only /cad-release pushes. Approve only if you are deliberately publishing.';
  if (project.kind === 'unknown') {
    return `Cadence rail: couldn't check whether this push can reach a protected branch: ${project.why}. ${publishing}`;
  }
  if (project.kind === 'none' || project.settings.bypass) return null;
  const because = (why) => `Cadence rail: this push ${why}. ${publishing}`;
  const unclear = 'so it may reach a protected branch';
  if (!plainDirs) return because(`runs in a repository the hook can't tell (-C ${dirs.find((d) => !PLAIN_WORD.test(d))}), ${unclear}`);
  const odd = [...opts, ...args].find((w) => !PLAIN_WORD.test(w));
  if (odd !== undefined) return because(`has a word the shell can change before git sees it (${odd}), ${unclear}`);
  if (opts.length) return because(`carries git ${opts[0]}, which can change its repository or its config, ${unclear}`);
  const before = calls.filter((c) => c.at < at);
  if (before.length !== at || before.some((c) => !SAFE_BEFORE.has(c.verb))) {
    return because(`comes after a command that can change its branch, its repository or its config, ${unclear}`);
  }
  const { reach, fromConfig } = pushTarget(args, readCurrentBranch(target), project.settings.protectedBranches);
  if (reach) return because(reach);
  if (!fromConfig) return null;
  const redirect = configRedirect(readPushConfig(target));
  return redirect && because(`lands where ${redirect} says, ${unclear}`);
}

// no process.exit below: exiting right after a stdout write can truncate it on a pipe
async function main() {
  const input = JSON.parse(readFileSync(0, 'utf8'));
  // they told Claude Code not to ask, so Cadence doesn't either
  if (input?.permission_mode === 'bypassPermissions') return;
  const command = String(input?.tool_input?.command || '');
  const cwd = input?.cwd || process.cwd();

  const calls = gitInvocations(command);
  const pushes = calls.filter((c) => c.verb === 'push');
  const requests = forgeRequests(command);

  /** @type {string[]} */
  const reasons = [];

  if (pushes.length || requests.length) {
    ({ readCurrentBranch, readPushConfig } = await import('./lib/git-head.mjs'));
    ({ spawnSync } = await import('node:child_process'));
    ({ fileURLToPath } = await import('node:url'));
    ({ programPath } = await import('./lib/test-seam.mjs'));

    // a request opened or merged asks, git.guard_bypass or not, in a project its .planning/ or the program names, and when the
    // program can't say
    const project = !requests.length ? null
      : planningRoot(cwd, hasForRequest) ? /** @type {const} */ ({ kind: 'project' }) : projectFor(cwd, 'request');
    if (project && project.kind !== 'none') {
      const merges = requests.some((r) => r.verb === 'merge');
      const unchecked = project.kind === 'unknown'
        ? `, and Cadence couldn't check whether it's for one of its projects: ${project.why}` : '';
      reasons.push(`Cadence rail: this ${merges ? 'merges' : 'opens'} a pull or merge request `
        + `(${requests[0].cli})${unchecked}. Approve only if you mean to ${merges ? 'merge' : 'open'} it yourself now.`);
    }

    // each push is judged in its own repo
    for (const push of pushes) {
      const reason = pushFor(push, calls, cwd);
      if (reason) reasons.push(reason);
    }
  }

  if (reasons.length) ask(reasons[0]);
}

main().catch(() => { /* never block on a guard failure */ });
