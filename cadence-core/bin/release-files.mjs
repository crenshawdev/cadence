#!/usr/bin/env node
// @ts-check
// release-files.mjs - set a release's version in the files of the project it's run in. /cad-release runs it before the merge, when git.release_files is on for the project.
'use strict';

import { releaseFiles } from './lib/agile-release-files.mjs';
import { CONTRACTS, rowReader } from './lib/arg-contract.mjs';
import { emit, emitCaught } from './lib/seam-io.mjs';

const argv = process.argv.slice(2);
const arg = rowReader(argv, CONTRACTS['release-files.mjs']);

try {
  emit(releaseFiles(process.cwd(), arg('', '--version'), new Date().toISOString().slice(0, 10)));
} catch (e) {
  emitCaught(e);
}
