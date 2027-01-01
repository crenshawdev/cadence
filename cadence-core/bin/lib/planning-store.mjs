// @ts-check
// planning-store.mjs - the one module every script write under `.planning` goes through
// node: builtins only, on purpose
// each primitive below is a thin pass to the node:fs call, same arguments and same thrown errors, so a caller that switches sees no change
// the model keeps writing its own documents with its Write tool; this is the rule for scripts
'use strict';

import { lstatSync, mkdirSync, renameSync, rmSync, writeFileSync } from 'node:fs';

// atomic write: write a sibling temp file and rename over the target, so a crash never leaves a torn file
// the temp name is unique per call (`<file>.<pid>.<n>.tmp`) and derived, never random; the last rename wins
// a symlink at the temp path is refused with a throw, or a planted `<file>.tmp` link could write bytes anywhere
// only the temp path is guarded, a symlinked target is replaced, which heals a tree an attack already touched
// cost: a planning file symlinked into a dotfiles tree is replaced on the next write

/** Bumped on every atomicWrite call, so no two share a temp path. */
let tmpSeq = 0;

/**
 * @param {string} file
 * @param {string} text
 * @throws when the temp path is a symlink - writing would follow it out of the tree
 */
export function atomicWrite(file, text) {
  const tmp = `${file}.${process.pid}.${tmpSeq++}.tmp`;
  // lstatSync so the link is classified, not its target. A stale temp from a crashed process is overwritten, no wedge
  let st = null;
  try { st = lstatSync(tmp); } catch { /* ENOENT is the ordinary case */ }
  if (st && st.isSymbolicLink()) {
    throw new Error(`atomicWrite refused: temp path is a symlink: ${tmp}`);
  }
  writeFileSync(tmp, text);
  renameSync(tmp, file);
}

/** Overwrite `file` with `data`, creating it. Not atomic: a crash can leave it torn, so a caller that needs more uses atomicWrite. @param {string} file @param {string | Uint8Array} data */
export function writeFile(file, data) {
  writeFileSync(file, data);
}

/** Create `dir` and any missing parents; an existing one is fine. @param {string} dir */
export function makeDir(dir) {
  mkdirSync(dir, { recursive: true });
}

/** Delete a directory and everything under it. @param {string} dir */
export function removeTree(dir) {
  rmSync(dir, { recursive: true });
}
