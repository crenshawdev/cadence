// @ts-check
// bounded-run.mjs - run one child under a time bound and say only how it went. Never throws.
// stdout is '' on any failure and stderr is dropped at the spawn: the default hands a failing child's stderr to the terminal.
'use strict';

import { execFileSync } from 'node:child_process';

/**
 * Run a command, bounded, and never throw. SIGKILL because a child that ignores SIGTERM outlives its own timeout.
 * `ok: false` means "this call didn't come back clean": a nonzero exit, a kill on the timeout and a failed start are one value.
 *
 * @param {string} bin @param {string[]} args
 * @param {{cwd?: string, timeout: number}} opts
 * @returns {{ok: boolean, stdout: string}}
 */
export function boundedRun(bin, args, { cwd, timeout }) {
  try {
    const stdout = execFileSync(bin, args, { cwd, timeout, killSignal: 'SIGKILL', encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
    return { ok: true, stdout };
  } catch {
    return { ok: false, stdout: '' };
  }
}
