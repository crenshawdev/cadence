#!/usr/bin/env node
// @ts-check
// PreToolUse hook: the inviolable git rails, enforced by the harness instead of prose, for Bash tool calls
// acts only inside a Cadence project and stays silent elsewhere. A .planning/ folder in the repository settles that,
// though a push from further down also asks Cadence's program for a project saved below it. Without one it asks the
// program; a push it knows no project for still takes a .planning/ above the repository, and a request takes one above
// a submodule or linked worktree without asking
// when the program can't say, a push and a request ask and say why, and a commit or merge goes through with a line that
// it wasn't checked
// git push asks when it can reach a protected branch or the rail can't rule that out
// a pull or merge request opened or merged with gh, glab or tea always asks
// git commit or git merge on a protected branch follows git.on_protected: ask (default), refuse (alias "deny") or allow
// git.guard_bypass true in both config layers turns the push and commit rails off; the request and merge rails stay
// an internal error exits 0, so a broken guard can't block work
'use strict';

import { existsSync, readFileSync, realpathSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { forgeRequests, gitInvocations, planningRoot, segments } from './lib/git-segments.mjs';

// the rails' modules load only when the command pushes, commits, merges, or opens or merges a request, since this hook
// runs on every Bash call
let mergeLayers, bothLayers, pathBelow, resolveProtectedBranches, readCurrentBranch, readPushConfig;
let spawnSync, fileURLToPath, programPath;

// push options taking a separate argument, skipped with it so the remote and the refspecs read right
const PUSH_OPT_WITH_ARG = new Set(['-o', '--push-option', '--receive-pack', '--exec', '--repo']);
// git takes any unambiguous prefix of a long option, so --mirr is --mirror
const EVERY_BRANCH = ['--all', '--branches', '--mirror'];
// a word no quoting, expansion or globbing can change, so what the rail reads is what git gets
const PLAIN_WORD = /^[A-Za-z0-9._/:+=@,-]+$/;
// git verbs that can run before a push in one command without moving its branch, its repository or its config
const SAFE_BEFORE = new Set(['add', 'commit', 'status', 'diff', 'log', 'show', 'tag', 'fetch', 'pull']);
// the commit and merge rails' list: these stage or read, so a commit or merge after one lands where it would have
const STAGES_OR_READS = new Set(['add', 'rm', 'mv', 'restore', 'status', 'diff', 'log', 'show', 'tag', 'fetch', 'pull']);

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

const BYPASS_KEY = 'git.guard_bypass';
const bypassed = (root) => bothLayers(root, [BYPASS_KEY]).keys[BYPASS_KEY].on;

// only ask and deny are permission decisions, and a line is for the user alone; with neither it writes nothing and
// Claude Code's own permission flow decides
function report(pick, line) {
  if (!pick && !line) return;
  const hookSpecificOutput = pick
    && { hookEventName: 'PreToolUse', permissionDecision: pick.decision, permissionDecisionReason: pick.reason };
  process.stdout.write(JSON.stringify({ hookSpecificOutput, systemMessage: line }) + '\n');
}

// the push and branch rails read the project's layers here, and each acts on a torn one
function readLayers(root) {
  // mergeLayers warnings[]: acted on by both callers; a layer that failed to parse is what decides protected_branches
  const { config, warnings, tornLayers } = mergeLayers(join(root, '.planning', 'config.json'));
  return { config, warnings, tornLayers };
}

// the protected-branch decision for a git commit or merge, or null; it returns so main can order the rails
// the bypass reaches the commit alone: a merge onto a protected branch is what the user kept this hook for
/**
 * @param {string} root the Cadence project's folder
 * @param {string} cwd
 * @param {'commit'|'merge'} verb
 * @returns {{decision: string, reason: string} | null}
 */
function branchDecision(root, cwd, verb) {
  if (verb === 'commit' && bypassed(root)) return null;
  const { config, warnings, tornLayers } = readLayers(root);
  const git = config.git || {};

  // keyed on a layer failing to parse, not a protected-branch hit, or it would only fire on main and miss a lost list
  // either layer, not just the repo's: a torn user-global file used to revert the rails to defaults in silence
  // the cost: while a global config is torn, every commit in every Cadence project asks, and the prompt names the file
  // each warning is the message for one torn layer, so the first one is the one to show
  const torn = tornLayers.length ? warnings : [];
  // one coercion for all readers, with the #38 lone-string handling
  const protectedBranches = resolveProtectedBranches(git);

  // "deny" is the harness's word, so accept it as an alias of refuse and keep a hard block hard (#38)
  const raw = git.on_protected === 'deny' ? 'refuse' : git.on_protected;
  const onProtected = raw || 'ask';
  const branch = readCurrentBranch(cwd);

  // computed before the torn arm: that arm returns ask, which would turn a configured deny into an ask
  const branchDecision = (() => {
    if (onProtected === 'allow') return null;
    if (!branch) return null; // not a repo / no commits - nothing to guard
    if (!protectedBranches.includes(branch)) return null;
    const refuse = onProtected === 'refuse';
    const what = verb === 'merge'
      ? (refuse
        ? 'Config git.on_protected=refuse blocks this merge - land the work through a pull or merge request.'
        : 'Land the work through a pull or merge request, or approve to merge here deliberately.')
      : (refuse
        ? 'Config git.on_protected=refuse blocks this commit - create a task branch first.'
        : 'Create a task branch first, or approve to commit here deliberately.');
    return {
      decision: refuse ? 'deny' : 'ask',
      reason: `Cadence rail: "${branch}" is a protected branch (git.protected_branches). ${what}`,
    };
  })();

  if (torn.length) {
    const note = `Cadence rail: ${torn[0]} - the branch rails are deciding with `
      + 'DEFAULTS, not your settings.';
    // a parse warning never produces a deny and never cancels one: a hard block keeps its decision and gains the reason
    if (branchDecision && branchDecision.decision === 'deny') {
      return { decision: 'deny', reason: `${note} ${branchDecision.reason}` };
    }
    return { decision: 'ask', reason: `${note} Fix the file, or approve to ${verb} under the defaults.` };
  }
  return branchDecision;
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
 * What Cadence's program knows about a folder, asked once a run.
 * @param {string} folder
 * @returns {{kind: 'project', folder: string, isOwnRepository: boolean} | {kind: 'none'} | {kind: 'unknown', why: string}}
 */
function askProgram(folder) {
  if (!answers.has(folder)) answers.set(folder, startProgram(folder));
  return answers.get(folder);
}

// it never throws: main swallows a throw, and the push would go through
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
    const project = answer?.ok === true ? answer.project : undefined;
    if (project === null) return { kind: 'none' };
    if (typeof project?.folder === 'string' && typeof project.is_own_repository === 'boolean') {
      return { kind: 'project', folder: project.folder, isOwnRepository: project.is_own_repository };
    }
    return unknown(run.stderr.trim() || 'the program gave no answer');
  } catch (e) {
    return unknown(/** @type {Error} */ (e).message);
  }
}

/**
 * Which project's settings count in a folder, for a push, a commit (a merge too) or a request.
 * @param {string} folder
 * @param {'push'|'commit'|'request'} kind
 * @returns {{kind: 'project', root: string} | {kind: 'none'} | {kind: 'unknown', why: string}}
 */
function projectFor(folder, kind) {
  const root = planningRoot(folder, kind === 'request' ? hasForRequest : has);
  // a push from further down may be from a project saved below that .planning/, and then its settings count
  if (root && (kind !== 'push' || root === folder)) return { kind: 'project', root };
  const known = askProgram(folder);
  if (root) {
    const further = known.kind === 'project' && pathBelow(realpathSync(root), known.folder);
    return { kind: 'project', root: further ? known.folder : root };
  }
  if (known.kind === 'unknown') return known;
  if (known.kind === 'project') {
    // in a repository inside the project, only a push is the project's business
    return kind === 'push' || known.isOwnRepository ? { kind: 'project', root: known.folder } : { kind: 'none' };
  }
  const above = kind === 'push' ? planningRoot(folder, hasPastGit) : null;
  return above ? { kind: 'project', root: above } : { kind: 'none' };
}

// the push decision, in the repository a plain -C names or the session directory; the bypass turns it off
// it stays quiet only when what it read is what git will run, so the shell, an earlier command or a global option
// that could change where the push lands makes it ask
function pushFor({ dirs, opts, args, at }, calls, cwd) {
  const plainDirs = dirs.every((d) => PLAIN_WORD.test(d));
  const target = plainDirs ? dirs.reduce((dir, d) => resolve(dir, d), cwd) : cwd;
  const project = projectFor(target, 'push');
  const publishing = 'Of Cadence, only /cad-release pushes. Approve only if you are deliberately publishing.';
  if (project.kind === 'unknown') {
    return { decision: 'ask', reason: `Cadence rail: couldn't check whether this push can reach a protected branch: ${project.why}. ${publishing}` };
  }
  if (project.kind === 'none' || bypassed(project.root)) return null;
  const { config, warnings, tornLayers } = readLayers(project.root);
  // a lost protected list can't say which branch is safe, so a torn layer asks on every push
  if (tornLayers.length) {
    return { decision: 'ask', reason: `Cadence rail: ${warnings[0]} - the push rail is deciding with DEFAULTS, so it asks. ${publishing}` };
  }
  const ask = (why) => ({ decision: 'ask', reason: `Cadence rail: this push ${why}. ${publishing}` });
  const unclear = 'so it may reach a protected branch';
  if (!plainDirs) return ask(`runs in a repository the hook can't tell (-C ${dirs.find((d) => !PLAIN_WORD.test(d))}), ${unclear}`);
  const odd = [...opts, ...args].find((w) => !PLAIN_WORD.test(w));
  if (odd !== undefined) return ask(`has a word the shell can change before git sees it (${odd}), ${unclear}`);
  if (opts.length) return ask(`carries git ${opts[0]}, which can change its repository or its config, ${unclear}`);
  const before = calls.filter((c) => c.at < at);
  if (before.length !== at || before.some((c) => !SAFE_BEFORE.has(c.verb))) {
    return ask(`comes after a command that can change its branch, its repository or its config, ${unclear}`);
  }
  const { reach, fromConfig } = pushTarget(args, readCurrentBranch(target), resolveProtectedBranches(config.git || {}));
  if (reach) return ask(reach);
  if (!fromConfig) return null;
  const redirect = configRedirect(readPushConfig(target));
  return redirect && ask(`lands where ${redirect} says, ${unclear}`);
}

// a -C argument as a path, or null when it can't be known: empty, $ or backtick, ~, or quoting that isn't one pair.
// the command text arrives before the shell expands it, so -C "$S" is the literal "$S" here
function literalDir(raw) {
  let w = raw;
  if (/^(["']).*\1$/s.test(w) && w.length >= 2) w = w.slice(1, -1);
  if (!w || /[$`"'\\]/.test(w) || w.startsWith('~')) return null;
  return w;
}

// where the -C paths lead from a folder; one that can't be read leaves you where you started, and comes back as unread
function followDirs(start, dirs) {
  let folder = start;
  for (const raw of dirs) {
    const dir = literalDir(raw);
    if (dir === null) return { folder: start, unread: raw };
    folder = resolve(folder, dir);
  }
  return { folder, unread: null };
}

// a git switch or checkout inside (, {, a prefix or a quote: the segment's head isn't git, but the branch still moves
const switchesInside = (words) => words.some((w, i) => /(^|[^\w-])git$/.test(w)
  && words.slice(i + 1).some((v) => /^["'(]?(switch|checkout)["')]*$/.test(v)));

/**
 * Where the commands before segment `at` leave a commit or merge: the directory an absolute cd moved it to, and
 * whether one can switch its branch or repository past what the rail follows. Cadence's own commits run set, [ and
 * for first, so anything that isn't git, a forge CLI or a directory change passes.
 * @param {{words: string[], join: string}[]} segs @param {{verb: string, at: number}[]} calls @param {number} at
 * @param {string} cwd
 * @returns {{dir: string, moved: boolean}}
 */
function landsFrom(segs, calls, at, cwd) {
  let dir = cwd;
  let moved = false;
  for (let i = 0; i < at; i++) {
    const { words, join } = segs[i];
    const [head, ...rest] = words;
    const name = head.slice(head.lastIndexOf('/') + 1);
    if (head === 'cd') {
      // followed only when it surely ran here and && runs the rest after it: after || or | it may not have, ; runs on
      // past a failed cd, & or | is a subshell, and a relative path goes wherever a CDPATH the hook can't see says
      const ran = ['', ';', '\n', '&&', '&'].includes(i ? segs[i - 1].join : '');
      const path = rest.length === 1 && rest[0].startsWith('/') && PLAIN_WORD.test(rest[0]);
      if (ran && join === '&&' && path) dir = resolve(dir, rest[0]);
      else moved = true;
    } else if (head === 'pushd' || head === 'popd' || name === 'gh' || name === 'glab' || name === 'tea') {
      moved = true;
    } else if (name === 'git') {
      if (!STAGES_OR_READS.has(calls.find((c) => c.at === i)?.verb ?? '')) moved = true;
    } else if (switchesInside(words)) {
      moved = true;
    }
  }
  return { dir, moved };
}

// a commit or merge after a command the rail can't follow asks in the project it lands in, unless its rail is off there
function movedDecision(verb, dirs, dir) {
  const project = projectFor(followDirs(dir, dirs).folder, 'commit');
  // unknown gets no ask either, so the line that it wasn't checked stays
  if (project.kind !== 'project' || (verb === 'commit' && bypassed(project.root))) return null;
  if (readLayers(project.root).config.git?.on_protected === 'allow') return null;
  return { decision: 'ask', reason: `Cadence rail: this ${verb} comes after a command that can change its branch or `
    + `its repository, so it may land on a protected branch (git.protected_branches). Approve only if it lands where you mean.` };
}

// what branchDecision says in the project a folder is in, null without one, or a pass when nobody could say
function decisionFor(folder, verb) {
  const project = projectFor(folder, 'commit');
  if (project.kind === 'unknown') {
    return { decision: 'pass', reason: `Cadence rail: this ${verb} wasn't checked for a protected branch: ${project.why}.` };
  }
  return project.kind === 'project' ? branchDecision(project.root, folder, verb) : null;
}

// the protected-branch decision for one git commit or merge, in the repository it lands in
// no -C means the session directory; a literal -C is followed cumulatively and policed only if it's a Cadence project
// a -C it can't resolve falls back to the session directory and says which value it couldn't follow
function branchFor(verb, dirs, cwd) {
  const { folder, unread } = followDirs(cwd, dirs);
  const d = decisionFor(folder, verb);
  if (unread === null || !d) return d;
  return {
    decision: d.decision,
    reason: `Cadence rail: cannot tell which repository \`git -C ${unread || '(no path)'}\` ${verb}s in, `
      + `so this read the session directory instead. ${d.reason.replace(/^Cadence rail: /, '')}`,
  };
}

// no process.exit below: exiting right after a stdout write can truncate it on a pipe
async function main() {
  const input = JSON.parse(readFileSync(0, 'utf8'));
  const command = String(input?.tool_input?.command || '');
  const cwd = input?.cwd || process.cwd();

  const calls = gitInvocations(command);
  const segs = segments(command);
  // a project is looked for only when there's something to judge; --abort and --quit back a merge out and land
  // nothing, but --continue makes the merge commit
  const judged = calls.filter((c) => c.verb === 'push' || c.verb === 'commit'
    || (c.verb === 'merge' && !c.args.some((w) => w === '--abort' || w === '--quit')));
  const requests = forgeRequests(command);

  /** @type {{decision: string, reason: string}[]} */
  const picks = [];

  if (judged.length || requests.length) {
    ({ mergeLayers, bothLayers, pathBelow } = await import('./lib/config-merge.mjs'));
    ({ resolveProtectedBranches } = await import('./lib/protected-branches.mjs'));
    ({ readCurrentBranch, readPushConfig } = await import('./lib/git-head.mjs'));
    ({ spawnSync } = await import('node:child_process'));
    ({ fileURLToPath } = await import('node:url'));
    ({ programPath } = await import('./lib/test-seam.mjs'));

    // a request opened or merged asks, bypass or not, in a project its .planning/ or the program names, and when the
    // program can't say
    const project = requests.length ? projectFor(cwd, 'request') : null;
    if (project && project.kind !== 'none') {
      const merges = requests.some((r) => r.verb === 'merge');
      const unchecked = project.kind === 'unknown'
        ? `, and Cadence couldn't check whether it's for one of its projects: ${project.why}` : '';
      picks.push({ decision: 'ask', reason: `Cadence rail: this ${merges ? 'merges' : 'opens'} a pull or merge request `
        + `(${requests[0].cli})${unchecked}. Approve only if you mean to ${merges ? 'merge' : 'open'} it yourself now.` });
    }

    // each push, commit or merge is judged in its own repo
    for (const call of judged) {
      if (call.verb === 'push') {
        const d = pushFor(call, calls, cwd);
        if (d) picks.push(d);
        continue;
      }
      const { dir, moved } = landsFrom(segs, calls, call.at, cwd);
      let d = branchFor(call.verb, call.dirs, dir);
      // the moved-branch ask only adds one: a deny the branch checked out earns stays a deny
      if (moved && d?.decision !== 'deny') d = movedDecision(call.verb, call.dirs, dir) ?? d;
      if (d) picks.push(d);
    }
  }

  // across every rail a deny beats an ask, and the first reason of that kind shows
  const pick = picks.find((p) => p.decision === 'deny') || picks.find((p) => p.decision === 'ask');
  report(pick, picks.find((p) => p.decision === 'pass')?.reason);
}

main().catch(() => { /* never block on a guard failure */ });
