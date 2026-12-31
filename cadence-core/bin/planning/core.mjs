// @ts-check
// planning/core.mjs - shared core of the planning seam: envelope helpers, the shared reader and the refusal composer
// ok, fail and read live here once; planning.mjs can't export them because importing it runs the dispatch
// a helper moves here once two handler families reach it; a second copy elsewhere is what helper-census.test.mjs stops
'use strict';

import { readFileSync } from 'node:fs';
import { emit } from '../lib/seam-io.mjs';

// raw argument list: arg-contract flags need the spelling, and parseArgs collapses bare, empty and flag-shaped into one
const ARGV = process.argv.slice(2);

const ok = (o) => emit({ ok: true, ...o });

const fail = (reason, detail, hint) =>
  emit({ ok: false, reason, ...(detail ? { detail } : {}), ...(hint ? { hint } : {}) });

/** Read a file or return null - absence is data here, never a crash. */
function read(file) {
  try { return readFileSync(file, 'utf8'); } catch { return null; }
}

/**
 * The refusal detail for the flag the door refused, which is --root: it's the only one this script has.
 * arg-contract names the flag and nothing else. bad-args, never the missing-flag-value throw: this file has no
 * e.seam catch arm, so that would read as internal.
 * @param {string} key the subcommand key the words resolved to
 * @param {string} flag @returns {string}
 */
function argRefusal(key, flag) {
  return `${key} ${flag} needs a path after it: --root <project root>`;
}

export { ARGV, argRefusal, fail, ok, read };
