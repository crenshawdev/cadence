#!/usr/bin/env node
// @ts-check
import { execFileSync } from 'node:child_process';
import { lstatSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { CONTRACTS, evaluateFlag } from './lib/arg-contract.mjs';
import { atomicWrite, makeDir, withPlanningFileLock } from './lib/planning-store.mjs';
import { judgeSprintStory } from './lib/project-homes.mjs';
import { emit, emitCaught } from './lib/seam-io.mjs';
import { redactUrl } from './lib/redact-url.mjs';
import { RECORD_TOKEN, RISK_DIFF_MAX_BUFFER, judgeRepo, resolveRange, riskRef } from './planning/core.mjs';
import { outsideReviewers } from './route.mjs';
import { ADAPTERS, reviewProvider } from './review-provider.mjs';

const dir = '.planning';
const bad = (detail) => { throw { seam: 'bad-args', detail }; };

function options(args) {
  const [cmd, ...argv] = args;
  if (cmd !== 'run') bad('use outside-review.mjs run');
  const row = CONTRACTS['outside-review.mjs'].run;
  const opts = { against: [] };
  for (const [flag, spec] of Object.entries(row)) {
    if (!argv.includes(flag)) continue;
    const parsed = evaluateFlag(argv, flag, spec);
    if (!parsed.ok) bad(`run needs a value for ${flag}`);
    if (parsed.value !== undefined && flag !== '--against') opts[flag.slice(2)] = parsed.value;
  }
  for (const [flag, spec] of Object.entries(row)) {
    if (spec.required && !argv.includes(flag)) bad(`run needs ${flag}`);
  }
  const seen = new Set();
  for (let i = 0; i < argv.length; i++) {
    const flag = argv[i];
    if (!Object.hasOwn(row, flag)) bad(`unexpected argument ${flag}`);
    if (flag === '--against') opts.against.push(argv[++i]);
    else {
      if (seen.has(flag)) bad(`duplicate flag ${flag}`);
      seen.add(flag);
      if (row[flag].type !== 'boolean') i++;
    }
  }
  return /** @type {Record<string, any>} */ (opts);
}

function contents(file) {
  if (!lstatSync(file).isFile()) bad(`${file} must be a regular file`);
  const text = readFileSync(file, 'utf8');
  if (!text.trim()) bad(`${file} is empty`);
  return text;
}

function numbered(file) {
  return [file, ...contents(file).split(/\r?\n/).map((line, i) => `${i + 1}: ${line}`)].join('\n');
}

function artifact(opts, top) {
  if (opts.path) return numbered(opts.path);
  const refs = opts.range.split('..');
  if (refs.length !== 2 || refs.some((r) => !riskRef(r))) bad('use --range <base>..<head>');
  const range = resolveRange(refs[0], refs[1], top);
  if (!range.ok) bad(range.error);
  // Resolve before diffing and disable external drivers so the clone cannot substitute another diff.
  const diff = execFileSync('git', ['-C', range.top, 'diff', '--no-ext-diff', '--no-textconv', range.base, range.head, '--'],
    { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: RISK_DIFF_MAX_BUFFER });
  if (!diff) bad('the selected range has an empty diff');
  return `Repository ${opts.repo || '.'} at ${range.base}..${range.head}\n${diff}`;
}

async function call({ voice, model, effort, keyFile, warnings, reason }, payload) {
  if (reason) return { voice, reason };
  try {
    const result = await reviewProvider({ provider: voice, model, effort, 'key-file': keyFile }, payload);
    const notes = [...warnings, ...(result.warnings || [])];
    return { voice, model, returned: { findings: result.findings },
      ...(result.redactions ? { redactions: result.redactions } : {}),
      ...(notes.length ? { warnings: notes } : {}) };
  } catch (e) {
    return { voice, reason: e.refusal?.reason || 'internal' };
  }
}

function mergeAdvisory(file, findings, repo, sprintReview) {
  makeDir(dirname(file));
  return withPlanningFileLock(file, () => {
    const saved = lstatSync(file, { throwIfNoEntry: false }) ? JSON.parse(contents(file)) : { findings: [] };
    if (!Array.isArray(saved?.findings)) bad(`${file} needs a findings array`);
    saved.findings.push(...findings);
    if (sprintReview) saved.gate = 'advisory';
    if (repo) saved.repo = repo;
    atomicWrite(file, JSON.stringify(saved) + '\n');
  }, 'review-locked');
}

async function run(opts) {
  if (!RECORD_TOKEN.test(opts.trigger)) bad('invalid --trigger');
  if (opts.sprint) {
    if (opts.phase !== undefined || opts.task) bad('use --sprint without --phase or --task');
    const judged = judgeSprintStory(dir, opts.sprint, opts.story);
    if (judged.ok === false) bad(judged.reason);
  } else if (opts.phase !== 0 || opts.story || (opts.task && !RECORD_TOKEN.test(opts.task))) {
    bad('use --sprint <file> [--story <file>] or --phase 0 [--task <slug>]');
  }
  if (Boolean(opts.range) === Boolean(opts.path) || (opts.path && opts.repo)) bad('use --range <base>..<head> [--repo <clone>] or --path <file>');
  if (opts.provider && !Object.hasOwn(ADAPTERS, opts.provider)) bad('unknown --provider');
  if (opts.advisory && resolve(opts.advisory) === resolve(opts.out)) bad('--out and --advisory must be separate files');
  const clone = judgeRepo('outside-review run', dir, opts);
  if (!clone.ok) return;
  const providers = outsideReviewers(opts.trigger, opts.decision, opts.provider);
  if (!providers) bad('unknown review trigger');
  const brief = readFileSync(new URL('../references/reviewer-brief.md', import.meta.url), 'utf8');
  const payload = {
    instruction: [brief, contents(opts['instruction-file'])].join('\n\n'),
    artifact: [artifact(opts, clone.top), ...opts.against.map((file) => `Check against ${numbered(file)}`)].join('\n\n'),
  };
  const voices = await Promise.all(providers.map((p) => call(p, payload)));
  makeDir(dirname(opts.out));
  atomicWrite(opts.out, JSON.stringify({ voices }) + '\n');
  const ran = voices.filter((v) => 'returned' in v);
  if (opts.advisory && ran.length) {
    const merged = mergeAdvisory(opts.advisory, ran.flatMap((v) => v.returned.findings), clone.repo, opts.sprint && !opts.story);
    if (merged.ok === false) return emit(merged);
  }
  emit({ ok: true, out: opts.out, ran: ran.map((v) => v.voice), dropped: voices.filter((v) => v.reason) });
}

try { await run(options(process.argv.slice(2))); } catch (e) { emitCaught(e, redactUrl); }
