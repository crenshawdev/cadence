// @ts-check
// planning/lease-check.mjs - `lease-check`: the file lease a story declares, enforced at the commit step
// repoRel, splitNul and parseStagedNameStatus live here because this handler is their only caller
// prose-agreement.test.mjs reads this file's bytes for the `undeclared-files` reason at its emitting site
'use strict';

import { execFileSync } from 'node:child_process';
import { readFileSync, realpathSync } from 'node:fs';
import { basename, dirname, join, relative, resolve as resolvePath, sep } from 'node:path';
import { ARGV, RISK_DIFF_MAX_BUFFER, fail, ok } from './core.mjs';
import { agileDir, sprintFile, sprintNumberOfDir, storyIdOfFile } from '../lib/agile-paths.mjs';
import { extendLease } from '../lib/agile-records.mjs';
import { CENSUSES } from '../lib/census-registry.mjs';
import { covers } from '../lib/lease-grammar.mjs';
import { nestedRepoOf } from '../lib/nested-repos.mjs';
import { localGitEnv } from '../lib/publish-authorization.mjs';
import { redactUrl } from '../lib/redact-url.mjs';
import { storyRecordFiles } from '../lib/story-files.mjs';
import { judgeSprintStory } from '../lib/project-homes.mjs';
import { appendEvent } from '../lib/trace.mjs';
import { emit } from '../lib/seam-io.mjs';

// the `files:` list is what the parallel gate proves independence from; an unnamed staged path voids it
// a seam, not a Write/Edit hook: a hook can't tell which plan is writing, and a misfiring rail gets deleted
// an unprovable lease is never a pass: a missing plan, unreadable staged set or unreadable `files:` is ok:false
// staged set via `--name-status -z -M`, `--ignore-submodules=none` so diff.ignoreSubmodules can't hide a gitlink: verbatim paths, both rename sides, and -M since diff.renames is user config
// split on 0x00 bytes, never decoded: invalid UTF-8 folds to U+FFFD; a path failing the round trip is refused by name
// an ignored nested repository (tests/, docs/) is its own index: each one a declared file reaches is read too, its paths spelled from the root

/** A path made repo-relative and separator-normalized, for comparison with git. */
function repoRel(top, p) {
  return relative(top, resolvePath(p)).split(sep).join('/');
}

/**
 * Split a NUL-separated stream into its raw field buffers, byte-exactly.
 *
 * @param {Buffer} buf
 * @returns {Buffer[]}
 */
function splitNul(buf) {
  /** @type {Buffer[]} */
  const fields = [];
  for (let start = 0; ;) {
    const i = buf.indexOf(0, start);
    if (i === -1) { fields.push(buf.subarray(start)); break; }
    fields.push(buf.subarray(start, i));
    start = i + 1;
  }
  return fields;
}

/** @param {Buffer} raw */
function quotePath(raw) {
  let s = '';
  for (const b of raw) {
    if (b === 0x22 || b === 0x5c) s += `\\${String.fromCharCode(b)}`;
    else if (b >= 0x20 && b < 0x7f) s += String.fromCharCode(b);
    else s += `\\${b.toString(8).padStart(3, '0')}`;
  }
  return `"${s}"`;
}

/**
 * Parse a `git diff --cached --name-status -z -M` stream into staged entries.
 * Records are NUL-separated fields, not lines: `R` (rename) and `C` (copy) take two paths, every other status one.
 * Takes a buffer split on 0x00, since decoding first folds invalid UTF-8 onto U+FFFD and merges two paths into one.
 * Paths that don't round-trip are listed under `unrepresentable` in Git's `core.quotePath` spelling.
 * Returns null on a truncated or unparseable stream, which the caller turns into `no-staged-set`.
 *
 * @param {Buffer} out
 * @returns {{
 *   entries: {path: string, status: string, source: string|null}[],
 *   unrepresentable: string[],
 * } | null}
 */
function parseStagedNameStatus(out) {
  const fields = splitNul(out);
  // -z terminates every field with a NUL, so the tail split is empty
  if (fields.length && fields[fields.length - 1].length === 0) fields.pop();
  /** @type {{path: string, status: string, source: string|null}[]} */
  const entries = [];
  /** @type {string[]} */
  const unrepresentable = [];
  /** A path decoded, or null when its bytes are not valid UTF-8. */
  const decodePath = (/** @type {Buffer} */ raw) => {
    const s = raw.toString('utf8');
    if (!Buffer.from(s, 'utf8').equals(raw)) {
      unrepresentable.push(quotePath(raw));
      return null;
    }
    return s;
  };
  for (let i = 0; i < fields.length;) {
    const status = fields[i++].toString('utf8');
    if (!status) return null;
    const paired = status[0] === 'R' || status[0] === 'C';
    if (i + (paired ? 2 : 1) > fields.length) return null;
    const rawSource = paired ? fields[i++] : null;
    const rawPath = fields[i++];
    if (rawPath.length === 0 || (rawSource !== null && rawSource.length === 0)) return null;
    const source = rawSource === null ? null : decodePath(rawSource);
    const path = decodePath(rawPath);
    // a path that didn't round-trip is in `unrepresentable` already; a U+FFFD spelling in `entries` would be a guess
    if (path === null || (rawSource !== null && source === null)) continue;
    entries.push({ path, status, source });
  }
  return { entries, unrepresentable };
}

/**
 * Whether the project root is Cadence's own repository: its `.claude-plugin/plugin.json` parses and names `cadence`.
 * CENSUSES holds Cadence's own counts, and its holders sit under `tests/`, a common path in user projects.
 * The check lives here, not in lib/census-registry.mjs, which is pure and leaves file reads to its caller.
 * @param {string} root
 * @returns {boolean}
 */
function censusesApply(root) {
  try {
    const manifest = JSON.parse(readFileSync(join(root, '.claude-plugin', 'plugin.json'), 'utf8'));
    return !!manifest && manifest.name === 'cadence';
  } catch {
    return false;
  }
}

/** @param {string} dir @param {string} sprint @param {string} story @param {string} top @param {string[]} paths */
function addFiles(dir, sprint, story, top, paths) {
  const agile = agileDir(dir);
  const n = sprintNumberOfDir(basename(dirname(sprint)));
  const id = storyIdOfFile(basename(story));
  if (n === null || id === null || resolvePath(dir, sprint) !== resolvePath(sprintFile(agile, n))) {
    return { ok: /** @type {const} */ (false), reason: 'bad-args', detail: 'lease-check --add needs the sprint and story records' };
  }
  const env = localGitEnv();
  const git = (cwd, ...args) => execFileSync('git', args, { cwd, env, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
  const main = git(top, 'worktree', 'list', '--porcelain', '-z').split('\0')[0].slice('worktree '.length);
  const linked = realpathSync(main) !== realpathSync(top);
  return extendLease(agile, id, n, paths, (path) => {
    const hit = nestedRepoOf(main, path);
    if (hit.ok === false) return { ok: false, reason: 'no-staged-set', detail: hit.detail };
    if (hit.repo && linked) return { ok: false, reason: 'needs-main-tree', detail: `${path} is in ${hit.repo}, which must be built in the main tree` };
    return hit;
  }, (repo) => {
    const cwd = join(main, repo);
    if (git(cwd, 'rev-parse', '--show-prefix')) return { ok: false, reason: 'bad-repo', detail: `${repo} is not a repository root` };
    try { return { ok: true, sha: git(cwd, 'rev-parse', '--verify', 'HEAD^{commit}') }; }
    catch (e) { return { ok: false, reason: 'clone-no-commit', detail: `${repo} has no readable HEAD to start a range: ${redactUrl(e && e.message ? e.message : String(e))}` }; }
  });
}

function cmdLeaseCheck(dir, opts) {
  const judged = judgeSprintStory(dir, opts.sprint, opts.story);
  if (judged.ok === false || judged.sprint === undefined || judged.story === undefined) {
    return fail('bad-args', `lease-check ${judged.ok === false ? judged.reason : 'needs --sprint <file> and --story <file>, the story whose lease is checked'}`,
      'name a plain file inside the agile folder for each, with no space or comma in its path, and give --story with'
      + ' --sprint - nothing was read');
  }
  const { sprint, story } = judged;
  // the census table is Cadence's own, so it applies only where the project is Cadence
  const applyCensuses = censusesApply(resolvePath(dir, '..'));
  const planFile = join(dir, story);
  // D-10: the story's record is read through the library, never parsed here; a record that doesn't read has no lease to measure
  const got = storyRecordFiles(dir, story);
  if (got.ok === false) {
    const planPath = planFile.split(sep).join('/');
    return emit({
      ok: false,
      reason: 'unparsed-lease',
      phase: sprint,
      plan: story,
      plan_file: planPath,
      detail: got.detail,
      hint: `make ${planPath} read as a valid story record - this gate measures the files list in it,`
        + ' and a record that does not read is no lease - then re-run this check',
    });
  }
  let declared = got.files;
  let additions = {};
  const paths = ARGV.flatMap((word, i) => word === '--add' ? [ARGV[i + 1]] : []);

  let top;
  /** @type {Buffer} */
  let stagedOut;
  try {
    top = execFileSync('git', ['rev-parse', '--show-toplevel'],
      { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
    if (paths.length) {
      const extended = addFiles(dir, sprint, story, top, paths);
      if (extended.ok === false) return emit(extended);
      declared = extended.files;
      additions = { added: extended.added, opened: extended.opened };
    }
    // no `encoding` on this call, on purpose: paths are bytes, and decoding them here would undo -z
    stagedOut = execFileSync('git',
      ['-C', top, 'diff', '--cached', '--ignore-submodules=none', '--name-status', '-z', '-M'],
      { stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: RISK_DIFF_MAX_BUFFER });
  } catch (e) {
    return fail('no-staged-set',
      `could not read the staged set: ${redactUrl(e && e.message ? e.message : String(e))}`,
      'run this from inside the git repository holding the staged commit - the lease is checked'
      + ' against `git diff --cached`, and this gate is not saying the commit is clean');
  }
  const parsed = parseStagedNameStatus(stagedOut);
  if (parsed === null) {
    return fail('no-staged-set',
      'the staged set could not be parsed: git --name-status -z returned a truncated record',
      'inspect what is staged by hand with `git diff --cached --name-status` and compare it against'
      + " the plan's files: list - the gate could not read it, so it is not saying the commit is"
      + ' clean');
  }
  // the root's index never holds a file inside an ignored clone, so each clone a declared file reaches is read beside it
  // a clone no declared file reaches is not read: nothing in it is this lease's to judge
  const reached = new Set();
  for (const d of declared) {
    const hit = nestedRepoOf(top, d);
    if (hit.ok === false) {
      return fail('no-staged-set',
        `could not tell whether ${hit.repo} is a nested repository: ${redactUrl(hit.detail)}`,
        'a declared file sits under a directory whose ignore status git could not read - the gate is not saying the commit is clean');
    }
    if (hit.repo !== null) reached.add(hit.repo);
  }
  // an exported GIT_DIR or GIT_INDEX_FILE would aim these reads back at the root's index, whatever -C says
  const env = localGitEnv();
  for (const nested of reached) {
    const cwd = join(top, nested);
    let nestedOut;
    try {
      // an empty or broken `.git` makes git walk up to the root's index, and its paths would be read as the clone's
      const prefix = execFileSync('git', ['-C', cwd, 'rev-parse', '--show-prefix'],
        { encoding: 'utf8', env, stdio: ['ignore', 'pipe', 'pipe'] }).trim();
      if (prefix !== '') throw new Error(`${nested} is not the top of a git repository`);
      nestedOut = execFileSync('git', ['-C', cwd, 'diff', '--cached', '--ignore-submodules=none', '--name-status', '-z', '-M'],
        { env, stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: RISK_DIFF_MAX_BUFFER });
    } catch (e) {
      return fail('no-staged-set',
        `could not read the staged set of ${nested}: ${redactUrl(e && e.message ? e.message : String(e))}`,
        `run this where ${nested} is a working git repository - a declared file lives there, and this gate`
        + ' is not saying the commit is clean');
    }
    const inner = parseStagedNameStatus(nestedOut);
    if (inner === null) {
      return fail('no-staged-set', `the staged set of ${nested} could not be parsed: git --name-status -z returned a truncated record`,
        `inspect what is staged in ${nested} by hand - the gate could not read it, so it is not saying the commit is clean`);
    }
    const at = (/** @type {string} */ p) => `${nested}/${p}`;
    parsed.entries.push(...inner.entries.map((e) => ({ ...e, path: at(e.path), source: e.source === null ? null : at(e.source) })));
    // already in git's quoted spelling, so the repository goes inside the quotes
    parsed.unrepresentable.push(...inner.unrepresentable.map((p) => `"${nested}/${p.slice(1)}`));
  }
  if (parsed.unrepresentable.length) {
    // neither side can spell these bytes, so refuse instead of matching two replacement characters
    return emit({
      ok: false,
      reason: 'unrepresentable-paths',
      phase: sprint,
      plan: story,
      plan_file: repoRel(top, planFile),
      unrepresentable: parsed.unrepresentable,
      hint: 'these staged paths are not valid UTF-8 and no plan file can name them'
        + ' - rename or unstage them, then re-run',
    });
  }
  // both sides of a rename are checked: the source is the one another plan may have declared
  const staged = [...new Set(parsed.entries.flatMap(
    (e) => (e.source === null ? [e.path] : [e.source, e.path])))];

  // what a declaration covers is lib/lease-grammar.mjs's answer: a trailing slash is a directory, the rest exact
  // the staged side isn't re-normalized: it arrives canonical through repoRel, and another pass re-breaks non-ASCII
  const undeclared = staged.filter((p) => !declared.some((d) => covers(d, p)));

  const common = {
    ...additions,
    phase: sprint,
    plan: story,
    plan_file: repoRel(top, planFile),
    staged: staged.length,
    declared: declared.length,
  };
  // which undeclared paths hold a hand-maintained count, joined by equality and not `covers`: each side is one file
  // two refusals: a path rode a commit, versus a census about to go red, where the remedy is amend and re-pin
  // Cadence's own table again: another project's `tests/trace.test.mjs` stays plain `undeclared-files`
  const holders = new Map((applyCensuses ? CENSUSES : []).map((e) => [e.holder, e]));
  const censusFiles = undeclared.filter((p) => holders.has(p));

  if (undeclared.length) {
    // emitted directly: fail has no channel for the offending list, and the list is the point of the refusal
    if (censusFiles.length) {
      // appended before the envelope, as risk-check does: appendEvent never throws, its `{written, reason}` rides along
      // this arm alone: the append is the distinguishing signal, and the record carries the census identity to join on
      const res = appendEvent(dir, {
        phase: sprint,
        plan: story,
        family: 'outcome',
        event: 'census_undeclared',
        censuses: censusFiles.map((f) => holders.get(f).id),
      });
      return emit({
        ok: false,
        reason: 'undeclared-census-files',
        ...common,
        undeclared,
        census_files: censusFiles,
        trace: { written: res.written, ...(res.reason ? { reason: res.reason } : {}) },
        hint: `add these paths to ${common.plan_file}'s files: list, or unstage`
          + ' them - the ones under census_files each hold a hand-maintained'
          + ' count this commit moves, so declaring one is also undertaking to'
          + ' re-pin its count in the same commit',
      });
    }
    return emit({
      ok: false,
      reason: 'undeclared-files',
      ...common,
      undeclared,
      hint: `add these paths to ${common.plan_file}'s files: list, or unstage them`,
    });
  }
  ok(common);
}

export { cmdLeaseCheck };
