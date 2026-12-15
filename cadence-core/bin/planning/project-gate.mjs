// @ts-check
// planning/project-gate.mjs - which projects a planning.mjs call may run on, judged before its handler does
// an agile project and a folder with no project in it both pass; a project that still holds phases is sent to /cad-agile, which moves it over
// a bare .planning gets an empty state file here, because the run record only appends in a stamped folder
'use strict';

import { lstatSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { ARGV, fail } from './core.mjs';
import { OLD_PATH, agileDir } from '../lib/agile-paths.mjs';
import { invalidHint, invalidReason } from '../lib/project-homes.mjs';
import { REBUILDABLE, emptyState, readState, stampEmpty, statePath } from '../lib/project-state.mjs';

/** @param {string} path */
const there = (path) => lstatSync(path, { throwIfNoEntry: false }) !== undefined;

/**
 * May this call's handler run? A refusal is emitted here, so a false answer means stop.
 * @param {string} dir the planning directory the call resolved @returns {boolean}
 */
export function gateProject(dir) {
  // Setup scans the source before it can move the planning records.
  const [command, sub] = ARGV.filter((word, i) => !word.startsWith('--') && !ARGV[i - 1]?.startsWith('--'));
  if (command === 'detect-surfaces' || command === 'detect-commands' || (command === 'test-policy' && sub === 'render')) return true;
  // no folder, or a file where it belongs, is the handler's to report
  let st = null;
  try { st = statSync(dir); } catch { /* absent */ }
  if (!st || !st.isDirectory()) return true;

  const got = readState(dir);
  if (got.kind === 'invalid' && got.reason === 'agile-path') return true;
  const phases = OLD_PATH.some((name) => there(join(dir, name)));
  // an agile folder whose marker is gone or damaged: its folder is all that still says which project this is
  if (there(agileDir(dir)) && !phases && (got.kind === 'absent' || (got.kind === 'invalid' && REBUILDABLE.includes(got.reason)))) {
    fail('agile-path', `${agileDir(dir)} is there but ${statePath(dir)} does not say the project is on the agile path`,
      'run /cad-agile here, which says how to put it right; nothing was changed');
    return false;
  }
  if (got.kind === 'invalid' && !(phases && REBUILDABLE.includes(got.reason))) {
    fail(invalidReason(got.reason), `${statePath(dir)}: ${got.reason} - ${got.detail}`, invalidHint(got.reason));
    return false;
  }
  if (phases || (got.kind === 'valid' && !emptyState(got.state))) {
    fail('old-path', `${dir} holds a project planned in phases, which Cadence no longer runs`,
      'run /cad-agile, which archives the phase files and puts the unfinished work in the backlog; nothing was changed');
    return false;
  }
  // a planning folder that is itself a link may point writes out of the tree, so nothing is stamped through it
  if (got.kind === 'absent' && !lstatSync(resolve(dir)).isSymbolicLink()) {
    const wrote = stampEmpty(dir);
    if (wrote.ok === false) {
      fail('state-write-failed', `${statePath(dir)}: ${wrote.reason} - ${wrote.detail}`, 'fix the cause the detail names and re-run; no state file was written');
      return false;
    }
  }
  return true;
}
