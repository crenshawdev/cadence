#!/usr/bin/env node
// @ts-check
// clear-point.mjs - tells a host that clears on its own (Headroom's auto-clear) that this is a safe point to clear,
// and which command picks up after it. One JSON line.
//   clear-point.mjs '<next command>'   the old path: the done-report's one suggestion, as "/cadence:cad-execute 3"
//   clear-point.mjs --agile            the agile path: marks /cadence:cad-agile while the release has a next step
// It writes only where the session asked, through HEADROOM_CLEAR_POINT; unset, it's a no-op that says so.
// It won't mark twice with nothing changed in between, so a step that keeps failing can't loop a clear-and-retry.
'use strict';

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, isAbsolute, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { emit, emitCaught } from './lib/seam-io.mjs';
import { CONTRACTS, rowReader } from './lib/arg-contract.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const AGILE_NEXT = '/cadence:cad-agile';
// the same shape Headroom accepts: one slash command, a plugin namespace at most, arguments on the same line.
// The name is matched alone: one pattern over the name and its arguments is the slow kind Sonar flags.
const NAME = /^\/[A-Za-z0-9_-]+(?::[A-Za-z0-9_-]+)?$/;

/** @param {string} next @returns {boolean} */
function isCommand(next) {
  if (/[\r\n]/.test(next)) return false;
  const gap = next.search(/[ \t]/);
  return NAME.test(gap === -1 ? next : next.slice(0, gap));
}

/** @param {string[]} args @returns {string} */
const git = (args) => execFileSync('git', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });

/**
 * The agile path's next step, or why there's none: a stop, a closed release or a refusal never earns a mark.
 * @returns {{ next: string } | { reason: string, detail: string }}
 */
function agileNext() {
  let got;
  try {
    got = JSON.parse(execFileSync('node', [join(HERE, 'agile.mjs'), 'next'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }));
  } catch {
    return { reason: 'agile', detail: 'agile.mjs next gave no answer' };
  }
  if (!got.ok) return { reason: 'agile', detail: `agile.mjs next refused: ${got.reason}` };
  if (!got.release || !got.next?.step) return { reason: 'agile', detail: 'no release is open with a next step' };
  return { next: AGILE_NEXT };
}

/**
 * What the tree looks like now, for this next command: HEAD and every change on top of it.
 * @param {string} next @returns {string}
 */
function fingerprint(next) {
  const head = (() => { try { return git(['rev-parse', 'HEAD']).trim(); } catch { return 'no-commit'; } })();
  return createHash('sha256').update(`${head}\n${git(['status', '--porcelain'])}\n${next}`).digest('hex');
}

/** @param {string} next */
function mark(next) {
  const point = process.env.HEADROOM_CLEAR_POINT;
  if (!point) return emit({ ok: true, marked: false, reason: 'off', detail: 'HEADROOM_CLEAR_POINT is unset: no host asked' });
  if (!isAbsolute(point)) return emit({ ok: false, marked: false, reason: 'path', detail: `HEADROOM_CLEAR_POINT is not an absolute path: ${point}`,
    hint: 'the host sets it; unset it or give it an absolute path, then re-run; nothing was written' });
  if (!isCommand(next)) return emit({ ok: false, marked: false, reason: 'usage', detail: `not one slash command: ${JSON.stringify(next)}`,
    hint: "pass the done-report's one suggestion, as '/cadence:cad-plan 2'; nothing was written" });

  let last;
  try {
    last = git(['rev-parse', '--git-path', 'cadence-clear-point']).trim();
  } catch {
    return emit({ ok: true, marked: false, reason: 'no-git', detail: 'not in a git repository, so no-progress can\'t be told' });
  }
  const now = fingerprint(next);
  const before = (() => { try { return readFileSync(last, 'utf8').trim(); } catch { return ''; } })();
  if (now === before) {
    return emit({ ok: true, marked: false, reason: 'no-progress', detail: `nothing changed since the last safe point, so ${next} isn't marked again` });
  }
  writeFileSync(point, JSON.stringify({ next }) + '\n');
  writeFileSync(last, now + '\n');
  emit({ ok: true, marked: true, next });
}

const argv = process.argv.slice(2);
const arg = rowReader(argv, CONTRACTS['clear-point.mjs']);

try {
  if (arg('', '--agile')) {
    const got = agileNext();
    if ('next' in got) mark(got.next);
    else emit({ ok: true, marked: false, ...got });
  } else if (argv.length === 1 && !argv[0].startsWith('--')) {
    mark(argv[0]);
  } else {
    emit({ ok: false, marked: false, reason: 'usage', detail: "usage: clear-point.mjs '<next command>' | --agile",
      hint: 'pass one next command or --agile; nothing was written' });
  }
} catch (e) {
  emitCaught(e);
}
