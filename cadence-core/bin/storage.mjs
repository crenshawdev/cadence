#!/usr/bin/env node
// @ts-check
// Starts the storage program built for this machine and gives back its one JSON answer and its exit code
// the program owns its arguments and refuses a bad one itself; this checks none
// a refusal of its own is one JSON object with exit code 1: an unknown system, a missing copy, one that won't start, one that ended badly
'use strict';

import { emit } from './lib/seam-io.mjs';
import { runStorageProgram } from './lib/storage-program.mjs';

const r = runStorageProgram(process.argv.slice(2));
if ('refusal' in r) {
  emit(r.refusal);
} else {
  process.stdout.write(r.stdout);
  process.exitCode = r.code;
}
