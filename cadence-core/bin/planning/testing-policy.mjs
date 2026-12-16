// @ts-check
// `test-policy render`: the committed form of the accepted testing policy
// named testing-policy, not test-policy, or node's default coverage exclusion skips it
// a file because GitHub Actions can only read what's committed
// check compares text and never runs an accepted command: a config from a clone mustn't choose what runs
// check --base <ref> reports what the config weakens against that ref, but doesn't fail it
// ci-status runs from the main session, never the verifier subagent; no run, no gh or another forge reads pending
// ci-status reads check runs first, then, when they would pass, the commit's workflow runs and the check runs again:
// a run of a workflow that supplies a required job holds the pass until it has a check run for that job and finishes it
// at the last read a completed run that didn't succeed holds it too, since GitHub leaves a cancelled run with no check runs
// a workflow run list that can't be read, or lacks the suite of a required job's check run in either read, reads pending
// a run run again keeps its suite, so a run past its first attempt only counts the check runs that are, by id, jobs of its current attempt
// an attempt's jobs that can't be read, or a run with no run_attempt, reads pending too
// --root is the project root, not --dir, which here is the planning directory
'use strict';

import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { tmpdir } from 'node:os';
import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { boundedRun } from '../lib/bounded-run.mjs';
import { readTestingPolicy } from '../lib/config-merge.mjs';
import { isForgeSlug } from '../lib/forge-decision.mjs';
import { onPath } from '../lib/on-path.mjs';
import { atomicWrite, makeDir, removeTree, writeFileNew } from '../lib/planning-store.mjs';
import { localGitEnv } from '../lib/publish-authorization.mjs';
import { emit } from '../lib/seam-io.mjs';
import { schemaPath } from '../lib/test-seam.mjs';
import { sleep } from '../lib/text-util.mjs';
import { fail, intFlag, ok, read } from './core.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
// the same file and the same CADENCE_CONFIG_SCHEMA override as config.mjs, resolved by the one schemaPath
const SCHEMA_PATH = schemaPath(join(HERE, '..', '..', 'config.schema.json'));

/** Where the committed policy lives, relative to the project root. */
export const POLICY_FILE = '.github/cadence/coverage-policy.json';

/** The schema's `testing.*` keys as [dotted path under testing, default], in schema order. */
function schemaKeys() {
  const keys = JSON.parse(readFileSync(SCHEMA_PATH, 'utf8')).keys;
  return Object.entries(keys).filter(([name]) => name.startsWith('testing.'))
    .map(([name, spec]) => /** @type {[string[], any]} */ ([name.split('.').slice(1), spec.default]));
}

/** The value at `path` under `from`, or undefined. */
function at(from, path) {
  let have = from;
  for (const p of path) have = have && typeof have === 'object' ? have[p] : undefined;
  return have;
}

/**
 * The policy in the `testing` section's own nested shape, keys in the schema's
 * order, every unset key at the schema's default. Applied to the config and to
 * the committed file alike, so a key one side omits does not read as a change.
 * @param {any} testing
 */
function fill(testing) {
  /** @type {Record<string, any>} */
  const policy = {};
  for (const [path, dflt] of schemaKeys()) {
    let into = policy;
    for (const p of path.slice(0, -1)) into = into[p] ||= {};
    const have = at(testing, path);
    into[path[path.length - 1]] = have === undefined ? dflt : have;
  }
  return policy;
}

/**
 * Why the config can't say whether a policy was accepted, or null. A torn layer
 * and a scope outside the enum must not read as "none was".
 * @param {{warnings: string[], tornLayers: string[], invalidScope: unknown}} config
 */
function unusableConfig({ warnings, tornLayers, invalidScope }) {
  if (tornLayers.length > 0) return { reason: 'config-unreadable', detail: warnings.join('; ') };
  if (invalidScope === null) return null;
  return { reason: 'invalid-scope', detail: `testing.scope is ${JSON.stringify(invalidScope)}, which is not focused, integrated or thorough, so no policy is accepted` };
}

const UNUSABLE_HINT = 'repair the config file the detail names, or run /cad-config --testing to set testing.scope, then re-run';

/**
 * The accepted policy with defaults filled - or null when the project accepted
 * none - the forge the project names, and why the config is unusable, if it is.
 * @param {string} root
 */
function effectivePolicy(root, snapshot = null) {
  const config = snapshot?.config || readTestingPolicy(join(root, '.planning', 'config.json'));
  return { policy: config.accepted ? fill(config.testing) : null, forgeProvider: config.forgeProvider, unusable: unusableConfig(config) };
}

// Keep git's glob rules while reading only the index and file contents of the selected commit.
export function withPolicyCommit(root, ref, inspect) {
  const temp = join(tmpdir(), `cad-policy-${randomUUID()}`);
  const env = { ...localGitEnv(), GIT_INDEX_FILE: join(temp, 'index') };
  const git = (...args) => execFileSync('git', ['-C', root, ...args],
    { encoding: 'utf8', env, stdio: ['ignore', 'pipe', 'pipe'] });
  const commit = git('rev-parse', '--verify', '--end-of-options', `${ref}^{commit}`).trim();
  makeDir(temp);
  try {
    git('read-tree', commit);
    const names = git('ls-files', '-z', '--', '.planning/config.json', POLICY_FILE, '.github/workflows').split('\0');
    const readAt = (path) => names.includes(path) ? git('show', `${commit}:${path}`) : null;
    const policy = readAt(POLICY_FILE);
    const file = join(temp, 'config.json');
    const stored = readAt('.planning/config.json');
    if (stored !== null) writeFileNew(file, stored);
    else if (policy !== null) {
      // Projects with ignored planning records commit their accepted policy separately.
      const local = readTestingPolicy(join(root, '.planning', 'config.json'));
      writeFileNew(file, JSON.stringify({ testing: JSON.parse(policy),
        git: { forge_provider: local.forgeProvider, forge_repo: local.forgeRepo } }));
    }
    const config = readTestingPolicy(file);
    const workflows = () => names.filter((name) => /^\.github\/workflows\/[^/]+\.ya?ml$/.test(name))
      .map((name) => normalize(readAt(name)));
    return inspect({ commit, config, env, policy, workflows });
  } finally { removeTree(temp); }
}

const SET_FORGE = 'run /cad-config --testing, or name the forge with config.mjs set git.forge_provider=<provider>';

const NO_POLICY_HINT = 'run /cad-config --testing to accept a testing policy first - until then the project behaves as it did before the policy existed';

/**
 * Write an accepted `testing` section's committed form under the project root; a file that already holds it isn't touched.
 * @param {string} root @param {any} testing
 */
export function writePolicy(root, testing) {
  const file = join(root, POLICY_FILE);
  const text = `${JSON.stringify(fill(testing), null, 2)}\n`;
  if (read(file) === text) return;
  makeDir(dirname(file));
  atomicWrite(file, text);
}

/**
 * @param {string} root
 */
function cmdRender(root) {
  const { policy, unusable } = effectivePolicy(root);
  if (unusable) return fail(unusable.reason, unusable.detail, UNUSABLE_HINT);
  if (!policy) {
    return fail('no-policy', 'testing.scope is unset, so no policy was accepted and there is nothing to render', NO_POLICY_HINT);
  }
  writePolicy(root, policy);
  return ok({ file: POLICY_FILE, policy });
}

/**
 * Text as a workflow comparison sees it: full-line YAML comments dropped, `\`
 * line continuations joined, whitespace runs collapsed to one space. Applied to
 * both sides, so a folded or continued command matches and a commented-out one
 * does not.
 * @param {string} text
 */
const normalize = (text) => text.split('\n').filter((l) => !/^\s*#/.test(l)).join('\n')
  .replace(/\\[ \t]*\r?\n/g, ' ').replace(/\s+/g, ' ').trim();

/** Every file directly under `<root>/.github/workflows/`, normalized. */
function workflowTexts(root) {
  const dir = join(root, '.github', 'workflows');
  try {
    return readdirSync(dir).filter((f) => /\.ya?ml$/.test(f)).sort()
      .map((f) => normalize(readFileSync(join(dir, f), 'utf8')));
  } catch { return []; }
}

/** Whether git tracks a file matching `glob`, asked of git so no glob parser is written here. */
function tracksMatch(root, glob, env = localGitEnv()) {
  // the exit status answers, stdout is dropped: a listing past the 1 MiB read buffer threw and read as "no match"
  try {
    execFileSync('git', ['-C', root, 'ls-files', '--error-unmatch', '--', `:(glob)${glob}`],
      { env, stdio: 'ignore' });
    return true;
  } catch { return false; }
}

/** Elements of `a` that `b` does not hold, as changes of `kind`. */
const only = (kind, a, b) => a.filter((/** @type {string} */ x) => !b.includes(x)).map((/** @type {string} */ name) => ({ kind, name }));

/**
 * What the current policy weakens or changes against the committed file at
 * `ref`, or null when git cannot resolve the ref. The ref goes after
 * `--end-of-options`, so it can never read as an option; the file is then read
 * at the commit it resolved to.
 * @param {string} root
 * @param {string} ref
 * @param {Record<string, any>} now
 */
function againstRef(root, ref, now) {
  const git = (/** @type {string[]} */ args) => execFileSync('git', ['-C', root, ...args],
    { encoding: 'utf8', env: localGitEnv(), stdio: ['ignore', 'pipe', 'ignore'] });
  let sha;
  try { sha = git(['rev-parse', '--verify', '--quiet', '--end-of-options', `${ref}^{commit}`]).trim(); } catch { return null; }
  let held = null;
  try { held = JSON.parse(git(['show', `${sha}:${POLICY_FILE}`])); } catch { /* none at that ref */ }
  if (!held || typeof held !== 'object') {
    return { ref, found: false, changes: [], note: `${POLICY_FILE} is absent or unreadable at ${ref}, so nothing is named` };
  }
  const was = fill(held);
  const changes = [];
  for (const metric of ['lines', 'branches', 'statements']) {
    const [from, to] = [was.coverage[metric], now.coverage[metric]];
    if (from > 0 && to === 0) changes.push({ kind: 'disabled', name: metric, from, to });
    else if (to > 0 && to < from) changes.push({ kind: 'lowered', name: metric, from, to });
  }
  changes.push(...only('exclude_added', now.coverage.exclude, was.coverage.exclude),
    ...only('include_removed', was.coverage.include, now.coverage.include),
    ...only('job_removed', was.required_jobs, now.required_jobs),
    ...only('command_added', now.coverage.commands, was.coverage.commands),
    ...only('command_removed', was.coverage.commands, now.coverage.commands));
  return { ref, found: true, changes };
}

/**
 * @param {string} root
 * @param {unknown} base @param {any} [snapshot]
 */
function cmdCheck(root, base, snapshot) {
  const { policy, forgeProvider, unusable } = effectivePolicy(root, snapshot);
  if (unusable) {
    return emit({ ok: false, ...unusable, hint: UNUSABLE_HINT, accepted: null, enforcement: 'unavailable', gate_found: null,
      problems: [unusable.detail], note: unusable.detail });
  }
  if (!policy) {
    if (snapshot && typeof base === 'string') {
      const previous = againstRef(root, base, fill({}));
      if (!previous) return fail('bad-ref', `${base} does not resolve to a commit`, 'supply an existing branch or commit as --base');
      if (previous.found) return emit({ ok: false, accepted: false, reason: 'policy-disagrees',
        detail: 'the commit removes the testing policy accepted on the base branch',
        hint: 'restore the committed policy and run the check again',
        base: { ...previous, changes: [{ kind: 'disabled', name: 'testing.scope' }] } });
    }
    return ok({ accepted: false,
      detail: 'testing.scope is unset, so no policy was accepted and there is nothing to check', hint: NO_POLICY_HINT });
  }
  const problems = [];
  const against = typeof base === 'string' ? againstRef(root, base, policy) : undefined;
  if (against === null) {
    return fail('bad-ref', `${JSON.stringify(base)} does not resolve to a commit in ${root}`,
      'name a branch, tag or commit that exists in the project repository - --base reads the committed policy file at that ref');
  }

  // The config against the file on disk. Whether it's really committed is git's answer, below.
  let committed = null;
  try { committed = JSON.parse(snapshot ? snapshot.policy : readFileSync(join(root, POLICY_FILE), 'utf8')); } catch { /* named below */ }
  if (!committed || typeof committed !== 'object') {
    problems.push(`${POLICY_FILE} is missing or unreadable`);
  } else {
    const theirs = fill(committed);
    for (const [path] of schemaKeys()) {
      const [mine, file] = [at(policy, path), at(theirs, path)];
      if (JSON.stringify(mine) !== JSON.stringify(file)) {
        problems.push(`testing.${path.join('.')} is ${JSON.stringify(mine)} in the config and ${JSON.stringify(file)} in ${POLICY_FILE}`);
      }
    }
  }

  const { coverage } = policy;
  for (const glob of coverage.include) {
    if (!tracksMatch(root, glob, snapshot?.env)) problems.push(`coverage.include "${glob}" matches no tracked file`);
  }

  // The config against the workflow files - GitHub Actions only.
  const enforcement = forgeProvider === 'github' ? 'available' : 'unavailable';
  // Null means nobody answered, which is not another forge. Nothing was compared, so it can't pass.
  const unsetForge = `git.forge_provider is unset, so the workflow files were not compared; ${SET_FORGE}`;
  if (forgeProvider === null) problems.push(unsetForge);
  /** @type {boolean|null} */
  let gate_found = null;
  if (enforcement === 'available') {
    const tracked = Boolean(committed) && tracksMatch(root, POLICY_FILE, snapshot?.env);
    if (committed && !tracked) problems.push(`${POLICY_FILE} is not tracked by git, so CI and check --base cannot read it; commit it`);
    const texts = snapshot ? snapshot.workflows() : workflowTexts(root);
    const named = (/** @type {string} */ s) => texts.some((t) => t.includes(normalize(s)));
    const missing = coverage.commands.filter((/** @type {string} */ c) => !named(
      c.split('{lines}').join(String(coverage.lines)).split('{branches}').join(String(coverage.branches))
        .split('{statements}').join(String(coverage.statements))));
    for (const c of missing) problems.push(`accepted command "${c}" is in no workflow file under .github/workflows/`);
    const absent = policy.required_jobs.filter((/** @type {string} */ j) => !named(j));
    for (const j of absent) problems.push(`required job "${j}" is named in no workflow file under .github/workflows/`);
    if (policy.required_jobs.length === 0) problems.push('no required job is configured');
    if (coverage.commands.length === 0 && ['lines', 'branches', 'statements'].some((m) => coverage[m] > 0)) {
      problems.push('testing.coverage.commands is empty while a coverage threshold is above 0, so no workflow command enforces it');
    }
    gate_found = tracked && coverage.commands.length > 0 && missing.length === 0
      && policy.required_jobs.length > 0 && absent.length === 0;
  }

  const answer = { accepted: true, enforcement, gate_found, problems, ...(snapshot ? { commit: snapshot.commit } : {}),
    ...(against ? { base: against } : {}),
    ...(enforcement === 'unavailable'
      ? { note: forgeProvider === null ? unsetForge : `git.forge_provider is ${JSON.stringify(forgeProvider)}: enforcement is GitHub Actions only, so the workflow files were not compared` }
      : {}) };
  if (problems.length === 0) return ok(answer);
  return emit({ ok: false, reason: 'policy-disagrees', detail: problems.join('; '),
    hint: `run planning.mjs test-policy render --root <project> to rewrite ${POLICY_FILE} from the config, or fix the workflow file the detail names`,
    ...answer });
}


// The longest one call keeps re-reading: under the host's 600-second ceiling on
// a foreground command, with room for the final read.
const MAX_WAIT_S = 540;
const POLL_MS = 15000;
const GH_TIMEOUT_MS = 30000;

/**
 * @typedef {{id?: number, name: string, status: string, conclusion: string|null, head_sha?: string, suite?: number|null, app?: string|null}} CheckRun
 * @typedef {{id?: number, workflow_id: number, check_suite_id: number, run_attempt?: unknown, status: string, conclusion: string|null, html_url?: string}} WorkflowRun
 */

/**
 * Every line `gh api --paginate --jq` printed, parsed: each page's `--jq` prints
 * one compact object per item, so the pages never have to be stitched into one
 * JSON document. Null when `gh` fails or prints something else.
 * @param {string[]} args
 * @returns {any[]|null}
 */
function readObjects(args) {
  const r = boundedRun('gh', ['api', '--paginate', ...args], { timeout: GH_TIMEOUT_MS });
  if (!r.ok) return null;
  try {
    const items = r.stdout.split('\n').filter((l) => l.trim()).map((l) => JSON.parse(l));
    return items.every((i) => i && typeof i === 'object') ? items : null;
  } catch { return null; }
}

/**
 * Every check run on one commit, every page. Null when it can't be read.
 * @param {string} slug
 * @param {string} sha
 * @returns {CheckRun[]|null}
 */
function readCheckRuns(slug, sha) {
  return readObjects(['--jq', '.check_runs[] | {id, name, status, conclusion, head_sha, suite: .check_suite.id, app: .app.slug}',
    `repos/${slug}/commits/${sha}/check-runs?per_page=100`]);
}

/**
 * Every workflow run on one commit, every page. `head_sha` matches the full SHA only.
 * @param {string} slug
 * @param {string} sha the full 40-character SHA
 * @returns {WorkflowRun[]|null}
 */
function readWorkflowRuns(slug, sha) {
  return readObjects(['--jq', '.workflow_runs[] | {id, workflow_id, check_suite_id, run_attempt, status, conclusion, html_url}',
    `repos/${slug}/actions/runs?head_sha=${sha}&per_page=100`]);
}

/**
 * A reader of one attempt's jobs, which reads each run's attempt once however often it is asked.
 * Pages of 50: a page of 100 answered 502 on runs of about 150 jobs. It gives the ids of the
 * jobs whose own `run_attempt` is the attempt asked for, or null when they can't be read.
 * @param {string} slug
 * @returns {(w: WorkflowRun) => Set<unknown>|null}
 */
function attemptReader(slug) {
  /** @type {Map<string, Set<unknown>|null>} */
  const seen = new Map();
  return (w) => {
    const key = `${w.id}/${w.run_attempt}`;
    if (!seen.has(key)) {
      const jobs = Number.isInteger(w.id) ? readObjects(['--jq', '.jobs[] | {id, run_attempt}',
        `repos/${slug}/actions/runs/${w.id}/attempts/${w.run_attempt}/jobs?per_page=50`]) : null;
      seen.set(key, jobs && new Set(jobs.filter((j) => j.run_attempt === w.run_attempt).map((j) => j.id)));
    }
    return seen.get(key) ?? null;
  };
}

/** A check run matches a job on its exact name or the name followed by ` (`, which is how a matrix job reads. */
const matchesJob = (/** @type {string} */ job, /** @type {unknown} */ name) => typeof name === 'string' && (name === job || name.startsWith(`${job} (`));

/**
 * One required job's answer from the runs that match it.
 * @param {string} job
 * @param {CheckRun[]} runs
 */
function judgeJob(job, runs) {
  const matches = runs.filter((r) => matchesJob(job, r.name));
  const finished = (/** @type {{status: string}} */ r) => r.status === 'completed';
  let answer = 'pending';
  if (matches.some((r) => finished(r) && r.conclusion !== 'success')) answer = 'fail';
  else if (matches.length > 0 && matches.every((r) => finished(r) && r.conclusion === 'success')) answer = 'pass';
  return { job, answer, runs: matches.map((r) => ({ name: r.name, status: r.status, conclusion: r.conclusion })) };
}

/** @param {Array<{answer: string}>} jobs */
const roll = (jobs) => jobs.some((j) => j.answer === 'fail') ? 'fail' : jobs.every((j) => j.answer === 'pass') ? 'pass' : 'pending';

/**
 * The required jobs a workflow run still owes. A workflow supplies a job when a
 * `github-actions` check run matching it belongs to one of its runs; each of its
 * unfinished runs (not completed, or completed as `action_required`) then needs a
 * check run of its own for that job, or the job waits on it. With `settled` set, a
 * run completed as anything but `success` counts as unfinished too. A run past its
 * first attempt shares its suite with the earlier attempts, so it needs a check run
 * and every one of its suite's must be a job of its current attempt. A run whose
 * attempt or jobs can't be read owes the job, and is added to `unread`. Null when a
 * `github-actions` check run for a required job belongs to a suite the list lacks.
 * @param {string[]} required
 * @param {CheckRun[]} checks
 * @param {WorkflowRun[]} listed
 * @param {(w: WorkflowRun) => Set<unknown>|null} jobsOf
 * @param {Set<WorkflowRun>} unread
 * @param {boolean} [settled]
 * @returns {Map<string, WorkflowRun[]>|null}
 */
function owedByWorkflowRuns(required, checks, listed, jobsOf, unread, settled = false) {
  const bySuite = new Map(listed.map((w) => [w.check_suite_id, w]));
  /** @type {Map<string, WorkflowRun[]>} */
  const owed = new Map();
  for (const job of required) {
    const mine = checks.filter((c) => matchesJob(job, c.name));
    const supplying = new Set();
    for (const c of mine) {
      if (c.app !== 'github-actions') continue;
      const w = bySuite.get(/** @type {number} */ (c.suite));
      if (!w) return null;
      supplying.add(w.workflow_id);
    }
    const waiting = listed.filter((w) => {
      if (!supplying.has(w.workflow_id)) return false;
      const attempt = w.run_attempt;
      if (typeof attempt !== 'number' || !Number.isInteger(attempt) || attempt < 1) { unread.add(w); return true; }
      if (!(w.status !== 'completed' || (settled ? w.conclusion !== 'success' : w.conclusion === 'action_required'))) return false;
      const own = mine.filter((c) => c.suite === w.check_suite_id);
      if (attempt === 1) return own.length === 0;
      const ids = jobsOf(w);
      if (ids === null) { unread.add(w); return true; }
      return own.length === 0 || own.some((c) => !ids.has(c.id));
    });
    if (waiting.length > 0) owed.set(job, waiting);
  }
  return owed;
}

const NO_CHECK_RUNS = 'gh api failed or timed out, so no check run could be read';
const NO_WORKFLOW_RUNS = 'the commit\'s workflow runs could not be read in full, so a run that still owes a required job might be missed';

/**
 * The pending answer for what the workflow runs owe, or null when they owe nothing.
 * @param {ReturnType<typeof judgeJob>[]} jobs
 * @param {Map<string, WorkflowRun[]>|null} owed
 * @param {Set<WorkflowRun>} unread the runs whose attempt could not be read
 */
function heldBy(jobs, owed, unread) {
  if (owed === null) return { overall: 'pending', reason: NO_WORKFLOW_RUNS, jobs: jobs.map((j) => ({ ...j, answer: 'pending' })) };
  if (owed.size === 0) return null;
  const urlsOf = (/** @type {WorkflowRun[]} */ ws) => [...new Set(ws.map((w) => w.html_url || `workflow run ${w.id}`))].join(', ');
  const all = [...owed.values()].flat();
  const reasons = [];
  if (all.some((w) => !unread.has(w))) reasons.push(`a workflow run has not passed a required job: ${urlsOf(all.filter((w) => !unread.has(w)))}`);
  if (all.some((w) => unread.has(w))) reasons.push(`a workflow run's attempt could not be read, so the required jobs it supplies are pending: ${urlsOf(all.filter((w) => unread.has(w)))}`);
  return {
    overall: 'pending', reason: reasons.join('; '),
    jobs: jobs.map((j) => (owed.has(j.job) ? { ...j, answer: 'pending' } : j)),
  };
}

/**
 * One reading of a commit's required jobs: the check runs, and when they would
 * pass, the workflow runs and the check runs once more, which decide.
 * @param {string} slug @param {string} sha @param {string[]} required
 * @returns {{overall: string, jobs: ReturnType<typeof judgeJob>[], reason?: string}}
 */
function readVerdict(slug, sha, required) {
  const judge = (/** @type {CheckRun[]} */ checks) => required.map((j) => judgeJob(j, checks));
  const jobsOf = attemptReader(slug);
  const owedBy = (/** @type {CheckRun[]} */ checks, /** @type {WorkflowRun[]|null} */ listed, settled = false) => {
    const unread = new Set();
    return { owed: listed ? owedByWorkflowRuns(required, checks, listed, jobsOf, unread, settled) : null, unread };
  };
  const first = readCheckRuns(slug, sha);
  if (first === null) return { overall: 'pending', jobs: [], reason: NO_CHECK_RUNS };
  const jobs = judge(first);
  const overall = roll(jobs);
  if (overall !== 'pass') return { overall, jobs };

  const full = first.find((c) => required.some((j) => matchesJob(j, c.name)) && /^[0-9a-f]{40}$/i.test(c.head_sha || ''))?.head_sha;
  const listed = full ? readWorkflowRuns(slug, full) : null;
  const early = owedBy(first, listed);
  const held = heldBy(jobs, early.owed, early.unread);
  if (held) return held;

  // a run can start and fail between the two reads, and the list then calls it completed without the first read showing it
  const last = readCheckRuns(slug, sha);
  if (last === null) return { overall: 'pending', jobs: [], reason: NO_CHECK_RUNS };
  const settled = judge(last);
  const answer = roll(settled);
  if (answer !== 'pass') return { overall: answer, jobs: settled };
  // a pass is held by any run that ended without success and left no check run for a required job; fail has won already
  const late = owedBy(last, listed, true);
  return heldBy(settled, late.owed, late.unread) ?? { overall: 'pass', jobs: settled };
}

/**
 * @param {string} root
 * @param {Record<string, any>} opts
 */
function cmdCiStatus(root, opts) {
  const sha = typeof opts.commit === 'string' ? opts.commit : '';
  if (!/^[0-9a-fA-F]{7,40}$/.test(sha)) {
    return fail('bad-args', '--commit must be 7 to 40 hexadecimal characters',
      'pass --commit <sha> naming the commit whose required jobs to read, as git rev-parse prints it');
  }
  let wait = 0;
  if (opts.wait !== undefined) {
    const w = intFlag(opts.wait, 0, '--wait must be a whole number of seconds, 0 or more',
      `pass --wait <seconds>, at most ${MAX_WAIT_S} (larger values are held to that), or drop it to read once`);
    if (!w.ok) return;
    wait = Math.min(w.value, MAX_WAIT_S);
  }
  const local = boundedRun('git', ['rev-parse', '--verify', '--quiet', `${sha}^{commit}`], { cwd: root, timeout: 10000 });
  let config;
  try {
    config = local.ok ? withPolicyCommit(root, sha, (snapshot) => snapshot.config)
      : readTestingPolicy(join(root, '.planning', 'config.json'));
  } catch {
    return fail('config-unreadable', `cannot read the testing policy at ${sha}`, UNUSABLE_HINT);
  }
  const { testing, accepted, forgeProvider, forgeRepo } = config;
  const unusable = unusableConfig(config);
  if (unusable) return fail(unusable.reason, unusable.detail, UNUSABLE_HINT);
  if (!accepted) return fail('no-policy', 'testing.scope is unset, so no policy was accepted and there are no required jobs to read', NO_POLICY_HINT);
  const required = Array.isArray(testing.required_jobs) ? testing.required_jobs : [];
  const answer = (/** @type {string} */ a, /** @type {Record<string, any>} */ more) => ({ commit: sha.toLowerCase(), answer: a, jobs: [], ...more });

  if (forgeProvider === null) {
    return ok(answer('pending', { reason: `git.forge_provider is unset, so no CI result was read; ${SET_FORGE}` }));
  }
  if (forgeProvider !== 'github') {
    return ok(answer('pending', { reason: `git.forge_provider is ${JSON.stringify(forgeProvider)}: CI results are read from GitHub only, so this stays pending until the checks run some other automated way` }));
  }
  if (required.length === 0) {
    return ok(answer('pending', { reason: 'testing.required_jobs is empty, so there is no job whose success could be read' }));
  }
  if (!isForgeSlug(forgeRepo)) {
    return fail('bad-forge-repo', `git.forge_repo ${JSON.stringify(forgeRepo)} is not an owner/repo name`,
      'set git.forge_repo to the GitHub repository as owner/repo with /cad-config, then re-run');
  }
  if (!onPath('gh')) {
    return ok(answer('pending', { reason: 'gh is not on PATH, so the check runs cannot be read; install and sign in to the GitHub CLI' }));
  }

  const deadline = Date.now() + wait * 1000;
  for (;;) {
    const { overall, jobs, reason } = readVerdict(String(forgeRepo), sha, required);
    const left = deadline - Date.now();
    if (overall !== 'pending' || left <= 0) return ok(answer(overall, { jobs, ...(reason ? { reason } : {}) }));
    sleep(Math.min(POLL_MS, left));
  }
}

/**
 * @param {string} _dir the planning directory
 * @param {string|undefined} sub
 * @param {Record<string, any>} opts
 */
export function cmdTestPolicy(_dir, sub, opts) {
  const root = typeof opts.root === 'string' ? opts.root : process.cwd();
  if (sub === 'render') return cmdRender(root);
  if (sub === 'check' && opts.commit !== undefined) {
    try { return withPolicyCommit(root, opts.commit, (snapshot) => cmdCheck(root, opts.base, snapshot)); }
    catch { return fail('bad-ref', `could not read the policy at ${opts.commit}`, 'check the commit and its policy files'); }
  }
  if (sub === 'check') return cmdCheck(root, opts.base);
  if (sub === 'ci-status') return cmdCiStatus(root, opts);
  return fail('usage', 'test-policy render | check | ci-status');
}
