// @ts-check
// nested-repos.mjs - which nested repository holds a project path: a git repository inside the root that the root ignores.
// Node builtins only. Consumer: planning/lease-check.mjs.
// decided from the path's spelling and its ancestors, never from the path existing: a declared file may not be written yet
// the answer carries a git failure instead of null: null says the root holds the path, and a caller refusing on doubt needs the difference
import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { join } from 'node:path';

/**
 * The root-relative directory (forward-slashed) of the innermost nested repository holding `path`, or null when the root's
 * own repository holds it. A directory lease ends in `/` and may be the repository's own directory.
 * A spelling no staged path can have (a `.` or `..` segment, an empty one, a leading `/`) names no repository.
 * `check-ignore` exit 1 is "not ignored", so that directory is not nested for this answer; any other failure comes back
 * as `{ok: false}` naming the directory.
 * @param {string} root the project root, a git repository
 * @param {string} path root-relative, forward-slashed
 * @returns {{ok: true, repo: string | null} | {ok: false, repo: string, detail: string}}
 */
export function nestedRepoOf(root, path) {
  const parts = path.split('/');
  const last = parts.pop(); // a file's name or a directory lease's empty tail: never a repository above the path
  if (parts.some((s) => s === '' || s === '.' || s === '..') || last === '.' || last === '..') return { ok: true, repo: null };
  for (let i = parts.length; i >= 1; i--) {
    const dir = parts.slice(0, i).join('/');
    if (!existsSync(join(root, dir, '.git'))) continue;
    try {
      // --no-index: without it check-ignore also globs the name over the index, so a clone `c[1]` beside a tracked `c1` reads as not ignored; the ignore rules alone decide here
      // `./` keeps a directory named `:(top)x` from being read as pathspec magic
      execFileSync('git', ['-C', root, 'check-ignore', '-q', '--no-index', '--', `./${dir}`], { stdio: 'pipe' });
      return { ok: true, repo: dir };
    } catch (e) {
      if (e && /** @type {{status?: number}} */ (e).status === 1) continue;
      return { ok: false, repo: dir, detail: e && /** @type {Error} */ (e).message ? /** @type {Error} */ (e).message : String(e) };
    }
  }
  return { ok: true, repo: null };
}
