#!/usr/bin/env node
// @ts-check
// git-branch.mjs - the workflow-facing seam over lib/branch-advice.mjs. It advises whether to create, stay
// or ask on the release branch, and never runs `checkout -b` itself. One JSON line.
//   decide [--dir <path>] [--branch <name>]
//     --dir is the planning root: absent means cwd, an empty or valueless one refuses.
//     The branch advice uses the same open release as the agile commands.
//     --branch overrides the current branch.
'use strict';

import { join } from 'node:path';
import { mergeLayers } from './lib/config-merge.mjs';
import { emit, emitCaught } from './lib/seam-io.mjs';
import { adviseBranch } from './lib/branch-advice.mjs';
import { answeredReleaseBranch } from './lib/agile-setup.mjs';
import { releaseLayers } from './lib/agile-git.mjs';
// no flag rule here: arg-contract declares them. `--dir` refuses though this seam mutates nothing, since an advisory
// reader answering about the wrong tree is the same quiet wrong answer
import { CONTRACTS, rowReader } from './lib/arg-contract.mjs';

function decide(dir, branchOverride) {
  // warnings[] rides every result: a torn layer means the advice came from defaults, and the caller has to see that
  const { config, layers, warnings } = mergeLayers(join(dir, '.planning', 'config.json'));
  const releaseBranch = answeredReleaseBranch({ layers: releaseLayers(dir, layers) });
  emit({ ok: true, ...adviseBranch(dir, config.git || {}, { branch: branchOverride, releaseBranch }), warnings });
}

// --- dispatch ----------------------------------------------------------------

const argv = process.argv.slice(2);
const cmd = argv[0];
/** This script's declared rows; a subcommand's row wins over the `'*'` row for flags every arm allows. */
const ROWS = CONTRACTS['git-branch.mjs'];
/** One flag of `sub` read through its declared row, never a second statement of what a flag may be. */
const arg = rowReader(argv, ROWS);

try {
  // `--dir` refuses on both axes, so empty, valueless and flag-shaped spellings raise the refusal below; absent is cwd
  // `--branch` falls back, so an unusable value reads as absent and `decide` derives the branch
  if (cmd === 'decide') {
    decide(arg('decide', '--dir') || process.cwd(), arg('decide', '--branch'));
  } else {
    emit({ ok: false, reason: 'usage',
      detail: 'subcommand: decide [--dir <path>] [--branch <name>]' });
  }
} catch (e) {
  emitCaught(e);
}
