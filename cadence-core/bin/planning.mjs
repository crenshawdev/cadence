#!/usr/bin/env node
// @ts-check
// planning.mjs - the seam the workflows' shared calls go through: invariants live here so workflow prose keeps the judgment
// The JSON shapes asserted in planning-detect.test.mjs are the interface, there is no spec file beyond them
// One JSON object on stdout: {ok:true,...} exit 0, or {ok:false, reason, detail?, hint?} exit 1
// Every parse problem degrades to ok:false, so this never blocks the spine
// Fields are additive-only, so don't rename one
// --root names the project root for commands that read source
// A new subcommand is a COMMANDS entry, never an if-chain
'use strict';

import { evaluateRow, subcommandKey, CONTRACTS } from './lib/arg-contract.mjs';
// ok, fail, read and HERE live in core.mjs; importing this file runs the dispatch, so modules can't take them from here
import { ARGV, argRefusal, fail } from './planning/core.mjs';

function parseArgs(argv) {
  const words = [];
  const opts = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a.startsWith('--')) {
      // Treat a flag without a following value as a boolean.
      const next = argv[i + 1];
      if (next === undefined || next.startsWith('--')) { opts[a.slice(2)] = true; }
      else { opts[a.slice(2)] = next; i++; }
    } else words.push(a);
  }
  return { words, opts };
}

// each arrow imports on call, inside the try, so a load failure is still ok:false internal
/** @type {Record<string, (opts: any) => Promise<unknown>>} */
const COMMANDS = {
  // --root names the PROJECT root
  // a --root with nothing usable after it is refused at the door, or it answers about the cwd and not the tree named
  'detect-commands': async (opts) =>
    (await import('./planning/detect-commands.mjs'))
      .cmdDetectCommands(typeof opts.root === 'string' ? opts.root : process.cwd()),
  // same --root row and refusal; --answered carries what a config layer already holds, absent means nobody answered
  'detect-surfaces': async (opts) =>
    (await import('./planning/detect-surfaces.mjs'))
      .cmdDetectSurfaces(typeof opts.root === 'string' ? opts.root : process.cwd(),
        'answered' in opts ? opts.answered : undefined),
};

try {
  const { words, opts } = parseArgs(ARGV);
  const [cmd] = words;
  // every flag the row declares is judged before any handler runs
  // it reads raw ARGV on purpose: parseArgs turns a bare flag into `true`, and the row tells those spellings apart
  // an absent flag is left to its handler
  const key = subcommandKey(words);
  const args = evaluateRow(ARGV, CONTRACTS['planning.mjs'], key);
  const handler = COMMANDS[cmd];
  // fail emits and returns, so the refusals chain here, and a second one outside would print a second JSON line
  // bad-args because this file has no e.seam arm
  if (!args.ok) fail('bad-args', argRefusal(key, args.detail), 'correct the flag the detail names and re-run - nothing was written');
  else if (!handler) fail('usage', `subcommand: ${Object.keys(COMMANDS).join(' | ')} (got: ${cmd || 'none'})`);
  else await handler(opts);
} catch (e) {
  fail('internal', e && e.message ? e.message : String(e));
}
