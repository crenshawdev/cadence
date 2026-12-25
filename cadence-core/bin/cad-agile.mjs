#!/usr/bin/env node
// @ts-check
// cad-agile.mjs - what /cad-agile looks up and saves in the Cadence 7 database
// Usage: cad-agile.mjs look       the project's open initiatives; writes nothing
//        cad-agile.mjs add-epic   saves the epic given as one line of JSON on stdin
'use strict';

import { spawnSync } from 'node:child_process';
import { readFileSync, realpathSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { projectNames } from './lib/config-merge.mjs';
import { emit, emitCaught } from './lib/seam-io.mjs';
import { isPlainObject } from './lib/text-util.mjs';

const DATABASE = join(dirname(fileURLToPath(import.meta.url)), '..', '..', 'database');
const PROGRAM = join(DATABASE, 'target', 'release', process.platform === 'win32' ? 'cadence-database.exe' : 'cadence-database');

/** @param {string} reason @param {string} detail @param {string} hint @returns {never} */
function refuse(reason, detail, hint) {
  throw Object.assign(new Error(detail), { refusal: { ok: false, reason, detail, hint } });
}

/** Run git here and keep what it says. LC_ALL=C keeps its messages in English. @param {string} dir @param {string[]} args */
const git = (dir, ...args) => spawnSync('git', args, { cwd: dir, encoding: 'utf8', env: { ...process.env, LC_ALL: 'C' } });

/** @param {string} folder */
function placeOf(folder) {
  const { repo, path } = projectNames(folder);
  return { repository: repo, folder: path };
}

/** @param {string} dir @returns {string[]} the folder and every one above it */
const upFrom = (dir) => (dirname(dir) === dir ? [dir] : [dir, ...upFrom(dirname(dir))]);

/** @param {string} call @param {string} dir @param {Record<string, any>} [request] @returns {any} */
function database(call, dir, request = {}) {
  const here = realpathSync(dir);
  const top = git(here, 'rev-parse', '--show-toplevel');
  const run = spawnSync(PROGRAM, [call], {
    encoding: 'utf8',
    input: JSON.stringify({
      ...request,
      places: upFrom(here).map(placeOf),
      new_project: placeOf(top.status === 0 ? top.stdout.trim() : here),
    }),
  });
  if (/** @type {any} */ (run.error)?.code === 'ENOENT') {
    refuse('no-database-program', `${PROGRAM} isn't there`, `run cargo build --release in ${DATABASE}, then try again; nothing was saved`);
  }
  if (run.status !== 0) {
    refuse('database', run.error?.message ?? run.stderr.trim().replace(/^cadence-database: /, ''), 'fix what the detail names, then try again; nothing was saved');
  }
  return JSON.parse(run.stdout);
}

/** @returns {Record<string, any>} */
function answersFromStdin() {
  let answers;
  try { answers = JSON.parse(readFileSync(0, 'utf8')); } catch { /* refused below */ }
  if (!isPlainObject(answers)) refuse('bad-answers', "the answers aren't a JSON object", 'send them as one line of JSON on standard input; nothing was saved');
  return answers;
}

const CALLS = {
  look: (/** @type {string} */ dir) => database('look', dir),
  'add-epic': (/** @type {string} */ dir) => database('add-epic', dir, { epic: answersFromStdin() }),
};

/** @param {string} call */
async function main(call) {
  try {
    if (!Object.hasOwn(CALLS, call)) return emit({ ok: false, reason: 'usage', detail: `the calls are ${Object.keys(CALLS).join(', ')}` });
    emit({ ok: true, ...await CALLS[call](process.cwd()) });
  } catch (e) {
    if (e.refusal) emit(e.refusal);
    else emitCaught(e);
  }
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) main(process.argv[2]);
