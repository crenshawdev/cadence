#!/usr/bin/env node
// @ts-check
// Packs the plugin's zip: every file git tracks at HEAD of this checkout, plus the five built copies of the storage program
// usage: node storage/pack.mjs <folder holding the five programs> <zip to write>
// a build tool, not a Cadence command: it prints plain text on stderr, exits 1 on a refusal and writes no zip then
'use strict';

import { spawnSync } from 'node:child_process';
import { chmodSync, copyFileSync, mkdirSync, mkdtempSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { PROGRAMS } from '../cadence-core/bin/lib/storage-program.mjs';

const CHECKOUT = join(dirname(fileURLToPath(import.meta.url)), '..');

/** @param {string} text */
function refuse(text) {
  process.stderr.write(`storage/pack.mjs: ${text}\n`);
  process.exitCode = 1;
}

/** Runs a command and throws what it said on stderr when it fails. @param {string} cmd @param {string[]} args @param {string} cwd */
function run(cmd, args, cwd) {
  const r = spawnSync(cmd, args, { cwd, encoding: 'utf8' });
  if (r.error || r.status !== 0) throw new Error(`${cmd} ${args[0]} failed: ${r.error ? r.error.message : r.stderr.trim()}`);
}

/** @param {string} path */
function isFile(path) {
  try { return statSync(path).isFile(); } catch { return false; }
}

function main() {
  const [from, to, ...extra] = process.argv.slice(2);
  if (!from || !to || extra.length) return refuse('usage: node storage/pack.mjs <folder holding the five programs> <zip to write>');
  const missing = Object.values(PROGRAMS).filter((name) => !isFile(join(from, name)));
  if (missing.length) return refuse(`no zip written, ${from} lacks ${missing.join(', ')}`);

  const work = mkdtempSync(join(tmpdir(), 'cad-pack-'));
  try {
    const plugin = join(work, 'plugin');
    mkdirSync(plugin);
    // git archive writes a tar, never the zip: it records no run permission for an ordinary file, and Claude Code keeps what the zip says
    run('git', ['-C', CHECKOUT, 'archive', '--format=tar', '-o', join(work, 'tracked.tar'), 'HEAD'], CHECKOUT);
    run('tar', ['-xf', join(work, 'tracked.tar'), '-C', plugin], work);
    mkdirSync(join(plugin, 'storage', 'programs'), { recursive: true });
    for (const name of Object.values(PROGRAMS)) {
      const file = join(plugin, 'storage', 'programs', name);
      copyFileSync(join(from, name), file);
      // GitHub's artifact step drops the run permission, so it is set here and not taken from what the file has
      chmodSync(file, name.endsWith('.exe') ? 0o644 : 0o755);
    }
    run('zip', ['-q', '-r', '-X', join(work, 'plugin.zip'), '.'], plugin);
    // a zip already there is replaced, never added to
    const out = resolve(to);
    rmSync(out, { force: true });
    copyFileSync(join(work, 'plugin.zip'), out);
  } catch (e) {
    refuse(`no zip written, ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

main();
