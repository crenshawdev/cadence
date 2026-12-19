// @ts-check
// storage-program.mjs - finds the built copy of the storage program that fits this machine and starts it
// the plugin carries the five copies in storage/programs/; nothing here builds one or fetches one
'use strict';

import { existsSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

/** The plugin's own root, from this file's place and never the current folder. */
export const PLUGIN_ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..', '..');

/** The copy for each system Node names as `platform/arch`; storage/pack.mjs packs these five. */
export const PROGRAMS = Object.freeze({
  'linux/x64': 'linux-x86_64',
  'linux/arm64': 'linux-aarch64',
  'darwin/x64': 'macos-x86_64',
  'darwin/arm64': 'macos-aarch64',
  'win32/x64': 'windows-x86_64.exe',
});

/** @param {string} reason @param {string} detail @param {string} [hint] */
function refusal(reason, detail, hint = 'run the command again, and report it if it keeps happening') {
  return { refusal: { ok: false, reason, detail, hint } };
}

const REINSTALL = 'reinstall the plugin from a release, which carries the built copies; a git checkout holds none';

/**
 * Starts this machine's copy with `args`, on this process's own stdin, and collects its whole answer.
 * @param {string[]} args
 * @param {string} [root] the plugin's root, for a caller that lays one out elsewhere
 * @returns {{ refusal: {ok: boolean, reason: string, detail: string, hint: string} } | { stdout: Buffer, code: number }}
 */
export function runStorageProgram(args, root = PLUGIN_ROOT) {
  const system = `${process.platform}/${process.arch}`;
  if (!Object.hasOwn(PROGRAMS, system)) {
    return refusal('unsupported-system', `this system is ${process.platform} on ${process.arch}, and the plugin carries no storage program for it`,
      `run Cadence on one of: ${Object.keys(PROGRAMS).join(', ')}`);
  }
  const path = join(root, 'storage', 'programs', /** @type {Record<string, string>} */ (PROGRAMS)[system]);
  if (!existsSync(path)) {
    return refusal('program-missing', `the storage program for this system is not at ${path}`, REINSTALL);
  }
  // stdout is collected so a program that dies partway through its answer leaves no half of one behind
  const r = spawnSync(path, args, { stdio: ['inherit', 'pipe', 'inherit'], maxBuffer: Infinity, windowsHide: true });
  if (r.error) {
    return refusal('program-not-started', `the storage program at ${path} could not be started: ${r.error.message}`, REINSTALL);
  }
  if (r.status !== 0 && r.status !== 1) {
    const how = r.status === null ? `was stopped by ${r.signal}` : `ended with exit code ${r.status}`;
    return refusal('program-failed', `the storage program at ${path} ${how}, so its answer is not used`);
  }
  return { stdout: r.stdout, code: r.status };
}
