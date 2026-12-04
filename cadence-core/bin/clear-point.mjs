#!/usr/bin/env node
// @ts-check
// clear-point.mjs - tells a host that clears on its own (Headroom's auto-clear) that this is a safe point to clear,
// and which command picks up after it. One JSON line.
//   clear-point.mjs '<next command>'   the old path: the done-report's one suggestion, as "/cadence:cad-execute 3"
//   clear-point.mjs --agile            the agile path: marks /cadence:cad-agile while the release has a next step
// It writes only where the session asked, through HEADROOM_CLEAR_POINT; unset, it's a no-op that says so.
// It won't mark again with nothing moved since the last mark: on the old path the tree's content, on the agile path
// the release's next step. So a step that keeps stopping gets one retry at most, never a clear-and-retry loop.
'use strict';

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { emit, emitCaught } from './lib/seam-io.mjs';
import { CONTRACTS, rowReader } from './lib/arg-contract.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const AGILE_NEXT = '/cadence:cad-agile';
// the bound agile.mjs gives its own children: a hung git or node can't hold the done step open
const TIMEOUT_MS = 10000;
// the same shape Headroom accepts: one slash command, a plugin namespace at most, arguments on the same line.
// The name is matched alone: one pattern over the name and its arguments is the slow kind Sonar flags.
const NAME = /^\/[A-Za-z0-9_-]+(?::[A-Za-z0-9_-]+)?$/;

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

/**
 * The agile path's next step, or why there's none: a closed release or a refusal never earns a mark.
 * @returns {{ next: string, step: string } | { reason: string, detail: string }}
 */
function agileNext() {
  let out;
  try {
    out = run(process.execPath, [join(HERE, 'agile.mjs'), 'next']);
  } catch (e) {
    // a refusal exits 1 with its JSON on stdout, and that's the part worth showing
    out = /** @type {{ stdout?: string }} */ (e).stdout;
  }
  let got;
  try {
    got = JSON.parse(String(out ?? ''));
  } catch {
    return { reason: 'agile', detail: 'agile.mjs next gave no answer' };
  }
  if (!got.ok) return { reason: 'agile', detail: `agile.mjs next refused: ${got.reason}${got.detail ? ` - ${got.detail}` : ''}` };
  if (!got.release || !got.next?.step) return { reason: 'agile', detail: 'no release is open with a next step' };
  return { next: AGILE_NEXT, step: [got.next.step, got.next.story?.id ?? got.next.id ?? ''].join(' ').trim() };
}

/**
 * The working tree's content as one tree id: tracked, untracked and an ignored .planning alike. It goes through a
 * throwaway copy of the index, so the real index never changes; git status names paths, not what's in them.
 * @returns {string}
 */
function treeId() {
  const top = run('git', ['rev-parse', '--show-toplevel']).trim();
  const index = gitPath('index');
  const scratch = mkdtempSync(join(tmpdir(), 'cad-clear-point-'));
  const env = { GIT_INDEX_FILE: join(scratch, 'index') };
  try {
    if (existsSync(index)) copyFileSync(index, env.GIT_INDEX_FILE);
    run('git', ['-C', top, 'add', '-A'], env);
    if (existsSync(join(top, '.planning'))) run('git', ['-C', top, 'add', '-A', '-f', '--', '.planning'], env);
    return run('git', ['-C', top, 'write-tree'], env).trim();
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

/** @param {string} next @param {string} [step] the agile step this mark is for, which progress has to move */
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
  const moved = step ?? treeId();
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
  if (agile && argv.length === 1) {
    const got = agileNext();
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
