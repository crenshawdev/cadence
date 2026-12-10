#!/usr/bin/env node
// @ts-check
// clear-point.mjs - tells a host that clears on its own (Headroom's auto-clear) that this is a safe point to clear,
// and which command picks up after it. One JSON line.
//   clear-point.mjs '<next command>'   the old path: the done-report's one suggestion, as "/cadence:cad-execute 3"
//   clear-point.mjs --agile            the agile path: marks /cadence:cad-next while agile.mjs step names a step
// It writes only where the session asked, through HEADROOM_CLEAR_POINT; unset, it's a no-op that says so.
// It won't mark again with nothing moved since the last mark: on the old path the working tree, on the agile path
// HEAD, the step and the story records. So a step that keeps stopping gets one retry at most, never a clear-and-retry loop.
'use strict';

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { basename, dirname, isAbsolute, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { emit, emitCaught } from './lib/seam-io.mjs';
import { CONTRACTS, rowReader } from './lib/arg-contract.mjs';
import { planningRoot } from './lib/git-segments.mjs';
import { agileDir, storiesDir } from './lib/agile-paths.mjs';
import { ROTATED_TRACE_FILE, TRACE_FILE } from './lib/trace.mjs';
import { READS_FILE, ROTATED_READS_FILE } from './lib/read-trace.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const AGILE_NEXT = '/cadence:cad-next';
// the bound agile.mjs gives its own children: a hung git or node can't hold the done step open
const TIMEOUT_MS = 10000;
// the same shape Headroom accepts: one slash command, a plugin namespace at most, arguments on the same line.
// The name is matched alone: one pattern over the name and its arguments is the slow kind Sonar flags.
const NAME = /^\/[A-Za-z0-9_-]+(?::[A-Za-z0-9_-]+)?$/;
// Cadence's own hooks append these on every tool call, so counting them would make every run look like progress.
// The prefix match takes their claim and rotation temps too.
const LOGS = [TRACE_FILE, ROTATED_TRACE_FILE, READS_FILE, ROTATED_READS_FILE];
const isLog = (/** @type {string} */ name) => LOGS.some((log) => name === log || name.startsWith(`${log}.`));

/** @param {string} next @returns {boolean} */
function isCommand(next) {
  if (/[\r\n]/.test(next)) return false;
  const gap = next.search(/[ \t]/);
  return NAME.test(gap === -1 ? next : next.slice(0, gap));
}

/** @param {string} bin @param {string[]} args @param {NodeJS.ProcessEnv} [env] @returns {string} */
const run = (bin, args, env) => execFileSync(bin, args, {
  encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'], timeout: TIMEOUT_MS, ...(env ? { env: { ...process.env, ...env } } : {}),
});

/** git's own path for `name`, absolute: --git-path answers relative to the cwd. @param {string} name */
const gitPath = (name) => resolve(run('git', ['rev-parse', '--git-path', name]).trim());

const head = () => { try { return run('git', ['rev-parse', 'HEAD']).trim(); } catch { return 'no-commit'; } };

/**
 * The step /cad-next would take, or why there's none: nothing waiting or a refusal never earns a mark.
 * @returns {{ next: string, step: string } | { reason: string, detail: string }}
 */
function agileStep() {
  let out;
  try {
    out = run(process.execPath, [join(HERE, 'agile.mjs'), 'step']);
  } catch (e) {
    // a refusal exits 1 with its JSON on stdout, and that's the part worth showing
    out = /** @type {{ stdout?: string }} */ (e).stdout;
  }
  let got;
  try {
    got = JSON.parse(String(out ?? ''));
  } catch {
    return { reason: 'agile', detail: 'agile.mjs step gave no answer' };
  }
  if (!got.ok) return { reason: 'agile', detail: `agile.mjs step refused: ${got.reason}${got.detail ? ` - ${got.detail}` : ''}` };
  if (!got.step || got.step === 'nothing') return { reason: 'agile', detail: 'nothing is waiting for /cad-next' };
  return { next: AGILE_NEXT, step: [got.step, got.sprint ?? ''].join(' ').trim() };
}

/** A file's size and modification time, or that it's gone; nothing is read or hashed. @param {string} path */
function stamp(path) {
  try {
    const s = statSync(path, { bigint: true });
    return `${s.size}:${s.mtimeNs}`;
  } catch {
    return 'gone';
  }
}

/**
 * Every file under `dir`, links left alone and Cadence's logs and transient risk carry left out.
 * @param {string} dir @param {string[]} out @returns {string[]}
 */
function walk(dir, out) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (isLog(entry.name) || entry.name === 'risk-carry') continue;
    const path = join(dir, entry.name);
    if (entry.isDirectory()) walk(path, out);
    else if (entry.isFile()) out.push(path);
  }
  return out;
}

/**
 * Where the work stands, cheaply: HEAD, each path git status lists with its size and time, and every file in the
 * project's .planning, which may be gitignored and may sit in a subfolder. It reads no content and writes nothing:
 * a big untracked file or an LFS filter costs a stat, not a copy into .git.
 * @returns {string}
 */
function treeState() {
  const top = run('git', ['rev-parse', '--show-toplevel']).trim();
  const lines = [head()];
  const listed = run('git', ['-C', top, 'status', '--porcelain=v1', '-z', '--untracked-files=all']).split('\0');
  for (let i = 0; i < listed.length; i++) {
    const entry = listed[i];
    if (!entry) continue;
    const path = entry.slice(3);
    // a rename or copy carries its old path as the next entry, with no status of its own
    if (entry[0] === 'R' || entry[0] === 'C') i++;
    if (!isLog(basename(path))) lines.push(`${entry.slice(0, 2)} ${path} ${stamp(join(top, path))}`);
  }
  const root = planningRoot(process.cwd(), (dir, name) => existsSync(join(dir, name)));
  if (root) {
    const planning = join(root, '.planning');
    for (const file of walk(planning, [])) lines.push(`P ${relative(top, file)} ${stamp(file)}`);
  }
  return lines.join('\n');
}

/**
 * Each story record's size and time, in name order: a build run that saves its plans and ends commits nothing when the records stay out of git.
 * @returns {string}
 */
function storyStamps() {
  const root = planningRoot(process.cwd(), (dir, name) => existsSync(join(dir, name)));
  if (!root) return '';
  const dir = storiesDir(agileDir(join(root, '.planning')));
  /** @type {string[]} */
  let names = [];
  try { names = readdirSync(dir).sort(); } catch { return ''; }
  return names.map((n) => `${n} ${stamp(join(dir, n))}`).join('\n');
}

/** @param {string} next @param {string} [step] the agile step this mark is for, which HEAD, the step or a story record has to move */
function mark(next, step) {
  const point = process.env.HEADROOM_CLEAR_POINT;
  if (!point) return emit({ ok: true, marked: false, reason: 'off', detail: 'HEADROOM_CLEAR_POINT is unset: no host asked' });
  if (!isAbsolute(point)) {
    return emit({ ok: false, marked: false, reason: 'path', detail: `HEADROOM_CLEAR_POINT is not an absolute path: ${point}`,
      hint: 'the host sets it; unset it or give it an absolute path, then re-run; nothing was written' });
  }
  if (!isCommand(next)) {
    return emit({ ok: false, marked: false, reason: 'usage', detail: `not one slash command: ${JSON.stringify(next)}`,
      hint: "pass the done-report's one suggestion, as '/cadence:cad-plan 2'; nothing was written" });
  }

  let last;
  try {
    last = gitPath('cadence-clear-point');
  } catch {
    return emit({ ok: true, marked: false, reason: 'no-git', detail: 'not in a git repository, so no-progress can\'t be told' });
  }
  // the step alone isn't enough: a build answers build for every wave of its sprint, and HEAD or a story record shows a wave or its plans moved
  const moved = step === undefined ? treeState() : `${head()}\n${step}\n${storyStamps()}`;
  const now = createHash('sha256').update(`${moved}\n${next}`).digest('hex');
  const before = (() => { try { return readFileSync(last, 'utf8').trim(); } catch { return ''; } })();
  if (now === before) {
    return emit({ ok: true, marked: false, reason: 'no-progress', detail: `nothing moved since the last safe point, so ${next} isn't marked again` });
  }
  // the fingerprint first: if it can't be kept, no mark goes out that the guard could never stop
  writeFileSync(last, now + '\n');
  writeFileSync(point, JSON.stringify({ next }) + '\n');
  emit({ ok: true, marked: true, next });
}

const argv = process.argv.slice(2);
const arg = rowReader(argv, CONTRACTS['clear-point.mjs']);

try {
  const agile = arg('', '--agile');
  if (agile && argv.length === 1 && !process.env.HEADROOM_CLEAR_POINT) {
    mark(AGILE_NEXT);
  } else if (agile && argv.length === 1) {
    const got = agileStep();
    if ('next' in got) mark(got.next, got.step);
    else emit({ ok: true, marked: false, ...got });
  } else if (!agile && argv.length === 1 && !argv[0].startsWith('--')) {
    mark(argv[0]);
  } else {
    emit({ ok: false, marked: false, reason: 'usage', detail: "usage: clear-point.mjs '<next command>' | --agile",
      hint: 'pass one next command or --agile, not both; nothing was written' });
  }
} catch (e) {
  emitCaught(e);
}
