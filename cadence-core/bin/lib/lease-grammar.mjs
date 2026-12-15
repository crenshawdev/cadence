// @ts-check
// a declaration ending in `/` is a directory lease and covers everything beneath it; any other covers only itself
// no substring matching, or a plan declaring `src/auth` would license `src/authority.js`
// no filesystem, so no symlink resolution (plans declare files not yet created), no case folding, no `..` handling
'use strict';

/**
 * Does `declaration` license `path`?
 *
 * @param {unknown} declaration one entry of a plan's declared files
 * @param {unknown} path a repo-relative path, or another declaration
 * @returns {boolean}
 */
export function covers(declaration, path) {
  if (typeof declaration !== 'string' || typeof path !== 'string') return false;
  if (!declaration.endsWith('/')) return declaration === path;
  return path.startsWith(declaration);
}

/**
 * Do two declarations reach any of the same files? Symmetric, because either
 * may be the directory lease containing the other.
 *
 * @param {unknown} a @param {unknown} b @returns {boolean}
 */
export function intersects(a, b) {
  return covers(a, b) || covers(b, a);
}
