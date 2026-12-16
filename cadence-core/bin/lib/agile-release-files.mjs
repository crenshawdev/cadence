// @ts-check
// agile-release-files.mjs - `release files`: with git.release_files on, the release's version goes into the manifests that exist
// no git child here: agile.mjs hands the git reads over, as it does for the release's record. Every check on every file comes before the first write
'use strict';

import { lstatSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { tagSafeVersion } from './agile-paths.mjs';
import { underAgileLock } from './agile-records.mjs';
import { atomicWrite } from './planning-store.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string, files?: string[]}} Refused */

/** The files a release governs, from the project folder. */
export const GOVERNED = ['.claude-plugin/plugin.json', 'package.json'];

/** @param {string} detail @param {string} hint @param {string} reason @param {string[]} [files] @returns {Refused} */
const no = (detail, hint, reason, files) => ({ ok: false, reason, detail, hint, ...(files ? { files } : {}) });

/**
 * `text` with the top-level `version` string set to `number`, and no other byte changed: the value's span is found by walking the JSON, never by printing it again.
 * @param {string} file @param {string} text @param {string} number @returns {{ok: true, text: string} | Refused}
 */
function setVersion(file, text, number) {
  const bad = (/** @type {string} */ why) => no(`${file} ${why}, so its version can't be set without changing something else`, `fix ${file} or take it out of the release by hand, then re-run; nothing was written`, 'bad-manifest');
  let parsed;
  try { parsed = JSON.parse(text); } catch { return bad("isn't valid JSON"); }
  if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed) || typeof parsed.version !== 'string') return bad('has no top-level version string');
  const span = topVersionSpan(text);
  if (span === null) return bad('has no top-level version string');
  return { ok: true, text: text.slice(0, span[0]) + JSON.stringify(number) + text.slice(span[1]) };
}

/**
 * Where the last top-level `"version": "..."` value sits in text that already parsed as an object, as [start, end) with its quotes, or null.
 * @param {string} text @returns {[number, number] | null}
 */
function topVersionSpan(text) {
  /** @type {[number, number] | null} */
  let found = null;
  let depth = 0;
  let last = '';
  /** @param {number} at the opening quote @returns {number} the index past the closing one */
  const endOfString = (at) => {
    let i = at + 1;
    while (text[i] !== '"') i += text[i] === '\\' ? 2 : 1;
    return i + 1;
  };
  const skipSpace = (/** @type {number} */ at) => {
    let i = at;
    while (' \t\r\n'.includes(text[i])) i++;
    return i;
  };
  for (let i = 0; i < text.length;) {
    const c = text[i];
    if (c === '"') {
      const end = endOfString(i);
      // a string right after `{` or `,` inside the top-level object is a key
      if (depth === 1 && (last === '{' || last === ',') && JSON.parse(text.slice(i, end)) === 'version') {
        const at = skipSpace(skipSpace(end) + 1);
        if (text[at] === '"') found = [at, endOfString(at)];
      }
      last = '"';
      i = end;
      continue;
    }
    if (c === '{' || c === '[') depth++;
    else if (c === '}' || c === ']') depth--;
    if (!' \t\r\n'.includes(c)) last = c;
    i++;
  }
  return found;
}

/**
 * What this call leaves of a governed file, from `text` as its copy reads.
 * @param {string} path @param {string} text @param {string} number
 */
function made(path, text, number) {
  return setVersion(path, text, number);
}

/**
 * Sets release `version` in the manifests, whichever of the two files exist. Every file is read and judged before any is written: HEAD is on the release branch, each file is one this
 * call can make its change to, and each holds no change that no commit has, except what a stopped run of this call left. `files` is every file that exists, changed or not, and `changed` the ones this run wrote.
 * @param {string} agile the agile folder @param {string} root the project folder @param {string} version
 * @param {{branch: string, today: string, current: () => string,
 *   unsaved: (paths: string[]) => any, headText: (path: string) => any}} reads the release branch's name, the UTC day, the branch HEAD is on, the files git says differ from HEAD and a file as HEAD holds it
 * @returns {{ok: true, files: string[], changed: string[]} | Refused}
 */
export function releaseFiles(agile, root, version, reads) {
  if (!tagSafeVersion(version)) {
    return no(`${JSON.stringify(version)} is not a version git takes as a tag, a folder name and a tag at once`, 'give --version a version like 1.0.0, then re-run; nothing was written', 'bad-version');
  }
  const number = version.replace(/^v/, '');
  return underAgileLock(agile, () => {
    const on = reads.current();
    if (on !== reads.branch) {
      return no(`HEAD is on ${on || 'no branch'}, and a release's files are set on the release branch ${reads.branch}`, `run git switch ${reads.branch}, then re-run; nothing was written`, 'wrong-branch');
    }
    /** @type {{path: string, text: string}[]} */
    const here = [];
    for (const path of GOVERNED) {
      const st = lstatSync(join(root, path), { throwIfNoEntry: false });
      if (st === undefined) continue;
      let text = null;
      if (st.isFile()) { try { text = readFileSync(join(root, path), 'utf8'); } catch { text = null; } }
      if (text === null) return no(`${path} is there but can't be read as a file`, `make ${path} a plain file, or take it out of the release by hand, then re-run; nothing was written`, 'file-unreadable');
      here.push({ path, text });
    }
    /** @type {Map<string, string>} */
    const next = new Map();
    for (const f of here) {
      const got = made(f.path, f.text, number);
      if (got.ok === false) return got;
      next.set(f.path, got.text);
    }
    // the workflow commits every file whole, so one holding a change no commit has stops the release, unless it is what a stopped run of this call left
    const differ = reads.unsaved(here.map((f) => f.path));
    if (differ.ok === false) return differ;
    const stray = [];
    for (const path of differ.files) {
      const disk = here.find((f) => f.path === path)?.text ?? null;
      const head = reads.headText(path);
      if (head.ok === false) return head;
      const ours = head.text === null ? [] : [head.text, head.text.replace(/\r?\n/g, '\r\n')];
      const left = ours.some((from) => { const got = made(path, from, number); return got.ok && got.text === disk; });
      if (!left) stray.push(path);
    }
    if (stray.length > 0) {
      return no(`${stray.join(', ')} holds changes that no commit has`, 'commit the changes or undo them, then re-run; nothing was written', 'unsaved-changes', stray);
    }
    /** @type {string[]} */
    const changed = [];
    try {
      for (const f of here) {
        const text = /** @type {string} */ (next.get(f.path));
        if (text === f.text) continue;
        atomicWrite(join(root, f.path), text);
        changed.push(f.path);
      }
    } catch (e) {
      return no(`${changed.length ? `${changed.join(', ')} changed, and then ` : ''}a file couldn't be written: ${/** @type {any} */ (e)?.message}`, 'fix what the detail names, then re-run; a re-run finishes what is left', 'write-failed');
    }
    return { ok: /** @type {const} */ (true), files: here.map((f) => f.path), changed };
  });
}
