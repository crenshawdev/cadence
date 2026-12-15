#!/usr/bin/env node
// @ts-check
// planning.mjs - the seam the workflows' shared calls go through: invariants live here so workflow prose keeps the judgment
// The JSON shapes asserted in planning.test.mjs are the interface, there is no spec file beyond them
// One JSON object on stdout: {ok:true,...} exit 0, or {ok:false, reason, detail?, hint?} exit 1
// Every parse problem degrades to ok:false, so this never blocks the spine
// Fields are additive-only, so don't rename one
// --dir overrides `.planning` for tests; --root names the project root for commands that read source
// A new subcommand is a COMMANDS entry, never an if-chain
// Before a handler runs, planning/project-gate.mjs says whether the project is one this Cadence runs
'use strict';

import {
  evaluateRow, evaluatePresence, subcommandKey, CONTRACTS, PRESENCE_RULES,
} from './lib/arg-contract.mjs';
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

// handlers get the trailing positional words as a 4th argument; only `recall` uses it, for its free-text query
// each arrow imports on call, inside the try, so a load failure is still ok:false internal
/** @type {Record<string, (dir: string, sub: string, opts: any, rest: string[]) => Promise<unknown>>} */
const COMMANDS = {
  // bare words are joined, not rejected: rejecting extras would turn a soft degrade into a hard failure
  recall: async (dir, _sub, opts, rest) =>
    (await import('./planning/recall.mjs')).cmdRecall(dir, rest.join(' '), opts),
  'task-record': async (dir, _sub, opts) =>
    (await import('./planning/task-record.mjs')).cmdTaskRecord(dir, opts),
  'lease-check': async (dir, _sub, opts) =>
    (await import('./planning/lease-check.mjs')).cmdLeaseCheck(dir, opts),
  // --root, never --dir, since it names the PROJECT root
  // a --root with nothing usable after it is refused at the door, or it answers about the cwd and not the tree named
  'detect-commands': async (_dir, _sub, opts) =>
    (await import('./planning/detect-commands.mjs'))
      .cmdDetectCommands(typeof opts.root === 'string' ? opts.root : process.cwd()),
  // same --root row and refusal; --answered carries what a config layer already holds, absent means nobody answered
  'detect-surfaces': async (_dir, _sub, opts) =>
    (await import('./planning/detect-surfaces.mjs'))
      .cmdDetectSurfaces(typeof opts.root === 'string' ? opts.root : process.cwd(),
        'answered' in opts ? opts.answered : undefined),
  trace: async (dir, sub, opts) => (await import('./planning/trace.mjs')).cmdTrace(dir, sub, opts),
  'risk-check': async (dir, sub, opts) =>
    (await import('./planning/risk-check.mjs')).cmdRiskCheck(dir, sub, opts),
  // --root, never --dir, same as detect-commands
  'test-policy': async (dir, sub, opts) =>
    (await import('./planning/testing-policy.mjs')).cmdTestPolicy(dir, sub, opts),
  // per-finding rulings from a gate fire, kept beside the sibling REVIEW file
  adjudication: async (dir, _sub, opts) =>
    (await import('./planning/adjudication.mjs')).cmdAdjudication(dir, opts),
  // the adjudicated gate's Markdown review file; the other gates keep their JSON
  'review-file': async (dir, _sub, opts) =>
    (await import('./planning/review-file.mjs')).cmdReviewFile(dir, opts),
  // a finished review-panel run, read from its run file, becomes the record's payload and the review file's input
  'workflow-run': async (dir, _sub, opts) =>
    (await import('./planning/workflow-run.mjs')).cmdWorkflowRun(dir, opts),
  deferred: async (dir, sub, opts) => {
    if (sub === 'record') return (await import('./planning/deferred-record.mjs')).cmdDeferredRecord(dir, opts);
    if (sub === 'list') return (await import('./planning/deferred-list.mjs')).cmdDeferredList(dir);
    return fail('usage', 'deferred record|list');
  },
  // Cadence's own queue, which sits beside the global config and not in a `.planning`
  capture: async (_dir, _sub, opts) => (await import('./planning/capture.mjs')).cmdCapture(opts),
};

try {
  const { words, opts } = parseArgs(ARGV);
  const [cmd, sub] = words;
  // every flag the row declares is judged before any handler runs, or a row saying `refuse` could still write through
  // it reads raw ARGV on purpose: parseArgs turns a bare flag into `true`, and the row tells those spellings apart
  // an absent flag is left to its handler, and opts isn't mutated or resolveTextFlag stops seeing its "never both" case
  const key = subcommandKey(words, CONTRACTS['planning.mjs']);
  const args = evaluateRow(ARGV, CONTRACTS['planning.mjs'], key);
  // the one presence rule a row can't state: a trace append settling a review fire owes at least one settled figure
  // without it a gate_pass carrying none cleared a blocking range while asserting nothing about it
  const owed = evaluatePresence(ARGV, PRESENCE_RULES['planning.mjs'], key);
  const handler = COMMANDS[cmd];
  // fail emits and returns, so the refusals chain here, and a second one outside would print a second JSON line
  // owed is the second arm so a malformed value still names its own flag; bad-args because this file has no e.seam arm
  if (!args.ok) {
    fail('bad-args', argRefusal(key, args.detail),
      'correct the flag the detail names and re-run - nothing was written. A value that itself'
      + ' starts with `--` cannot be protected by a bare `--` separator here: every `--`-prefixed'
      + ' word is read as a flag that consumes the next one, so send such a value through the'
      + ' matching `--<name>-file` flag where one exists');
  }
  else if (!owed.ok) {
    fail('bad-args', `${key} ${owed.flag} ${owed.value} needs at least one of `
      + `${owed.requires.join(', ')} - the settled figures this receipt reports`,
      'a receipt that settles a review fire carries the counts the `adjudication` envelope'
      + ' returned, zeroes included, so the seam can recount them against the committed record'
      + ' - add them and re-run. A receipt that settles nothing takes no figures: send `--event'
      + ' rearm` or `--event deferral` instead. Nothing was written');
  }
  else if (!handler) fail('usage', `subcommand: ${Object.keys(COMMANDS).join(' | ')} (got: ${cmd || 'none'})`);
  else {
    const planningDir = args.values['--dir'] || '.planning';
    // a capture goes to Cadence's own queue, so it runs whatever project it was typed in
    const { gateProject } = await import('./planning/project-gate.mjs');
    if (cmd === 'capture' || gateProject(planningDir)) await handler(planningDir, sub, opts, words.slice(1));
  }
} catch (e) {
  fail('internal', e && e.message ? e.message : String(e));
}
