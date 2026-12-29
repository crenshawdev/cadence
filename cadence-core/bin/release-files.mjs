#!/usr/bin/env node
// @ts-check
// release-files.mjs - set a release's version in the files of the project it's run in, when that project's own settings have git.release_files on. /cad-release runs it before the merge.
'use strict';

import { releaseFiles } from './lib/agile-release-files.mjs';
import { CONTRACTS, rowReader } from './lib/arg-contract.mjs';
import { bothLayers } from './lib/config-merge.mjs';
import { emit, emitCaught } from './lib/seam-io.mjs';

const KEY = 'git.release_files';

const argv = process.argv.slice(2);
const arg = rowReader(argv, CONTRACTS['release-files.mjs']);

/** @param {string} root @param {string} number */
function run(root, number) {
  const { repoFile, globalFile, keys } = bothLayers(root, [KEY]);
  const { repo, global } = keys[KEY];
  // a no is only a no when somebody could read it
  if (repo === 'unreadable' || global === 'unreadable') {
    return emit({ ok: false, reason: 'config', detail: `Cadence's settings can't be read, so nobody knows whether ${KEY} is on`, hint: `Fix ${globalFile} or ${repoFile}, whichever is broken` });
  }
  // only the project's own yes counts, so the user's file can't rewrite a repository that never asked
  if (repo !== 'set') return emit({ ok: true, files: [], changed: [] });
  emit(releaseFiles(root, number, new Date().toISOString().slice(0, 10)));
}

try {
  run(process.cwd(), arg('', '--version'));
} catch (e) {
  emitCaught(e);
}
