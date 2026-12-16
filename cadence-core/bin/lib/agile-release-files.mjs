// @ts-check
// agile-release-files.mjs - `release files`: with git.release_files on, the release's version goes into the manifests that exist and the changelog's Unreleased entries move under a dated heading
// no git child here: agile.mjs hands the git reads over, as it does for the release's record. Every check on every file comes before the first write
'use strict';

import { lstatSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { tagSafeVersion } from './agile-paths.mjs';
import { underAgileLock } from './agile-records.mjs';
import { atomicWrite } from './planning-store.mjs';
import { fenceScanner } from './text-util.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string, files?: string[]}} Refused */

/** The files a release governs, from the project folder. */
export const GOVERNED = ['.claude-plugin/plugin.json', 'package.json', 'CHANGELOG.md'];
const CHANGELOG = 'CHANGELOG.md';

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

/** Whether a changelog line is an entry: not blank, not a heading and not a link definition, outside a code fence its fence lines count as text. @param {string} line @param {boolean} fenced */
const isEntry = (line, fenced) => fenced || !(line.trim() === '' || /^ {0,3}#{1,6}(\s|$)/.test(line) || /^ {0,3}\[[^\]]+\]:\s*\S/.test(line));

/**
 * `line` without its HTML comments, and whether one is still open at its end. A comment's text stays in the file; it only isn't an entry.
 * @param {string} line @param {boolean} open whether a comment is open where the line starts @returns {{rest: string, open: boolean}}
 */
function outsideComments(line, open) {
  let rest = '';
  let inside = open;
  for (let i = 0; i < line.length;) {
    const at = line.indexOf(inside ? '-->' : '<!--', i);
    if (at < 0) { if (!inside) rest += line.slice(i); break; }
    if (!inside) rest += line.slice(i, at);
    i = at + (inside ? 3 : 4);
    inside = !inside;
  }
  return { rest, open: inside };
}

/**
 * The changelog as this call leaves it for release `number`: the Unreleased entries under `## [<number>] - <date>`, an empty Unreleased above it. `date` is the UTC date, handed in by the caller.
 * @param {string} text @param {string} number @param {string} date @returns {{ok: true, text: string} | Refused}
 */
function dateChangelog(text, number, date) {
  const lines = text.split('\n');
  const fence = fenceScanner();
  const plain = lines.map((line) => line.replace(/\r$/, ''));
  const fenced = plain.map((line) => fence(line));
  const heading = plain.map((line, i) => (fenced[i] ? null : line));
  const unreleased = heading.findIndex((l) => l !== null && /^## \[unreleased\]/i.test(l));
  const own = heading.findIndex((l) => l !== null && l.startsWith(`## [${number}]`));
  /** The entries a section holds, from the line after its heading to the next one. @param {number} at */
  const entries = (at) => {
    if (at < 0) return 0;
    let n = 0;
    let open = false;
    for (let i = at + 1; i < lines.length; i++) {
      if (/^ {0,3}#{1,2}(\s|$)/.test(heading[i] ?? '')) break;
      if (fenced[i]) { n++; continue; }
      const seen = outsideComments(plain[i], open);
      open = seen.open;
      if (isEntry(seen.rest, false)) n++;
    }
    return n;
  };
  const loose = entries(unreleased);
  const filed = entries(own);
  if (unreleased < 0 && own < 0) {
    return no(`${CHANGELOG} has neither an "## [Unreleased]" heading nor a section for ${number}`, `add an "## [Unreleased]" heading with the release's entries under it, commit it, then re-run; nothing was written`, 'changelog-no-heading');
  }
  if (loose === 0 && filed === 0) {
    return no(`${CHANGELOG} holds no entries for ${number}: its Unreleased section is empty${own >= 0 ? ` and so is its section for ${number}` : ''}`, 'write the release\'s entries under Unreleased, commit them, then re-run; nothing was written', 'changelog-empty');
  }
  if (own >= 0 && loose > 0) {
    return no(`${CHANGELOG} has a section for ${number} and ${loose} line${loose === 1 ? '' : 's'} of entries still under Unreleased, which would be left out of the release`, `move those entries under the ${number} section, commit the change, then re-run; nothing was written`, 'changelog-entries-left');
  }
  // the version's section holds the entries already: nothing to move, and its date stays
  if (loose === 0) return { ok: true, text };
  const eol = text.includes('\r\n') ? '\r' : '';
  // the heading goes in below the Unreleased one and the blank lines after it, so no text moves
  let at = unreleased + 1;
  while (at < lines.length - 1 && lines[at].replace(/\r$/, '').trim() === '') at++;
  const put = [`## [${number}] - ${date}${eol}`, eol];
  if (at === unreleased + 1) put.unshift(eol);
  return { ok: true, text: [...lines.slice(0, at), ...put, ...lines.slice(at)].join('\n') };
}

/** The date the changelog already gives release `number`, null when it has no such dated heading. @param {string} text @param {string} number */
function datedAs(text, number) {
  const fence = fenceScanner();
  for (const raw of text.split('\n')) {
    const line = raw.replace(/\r$/, '');
    if (fence(line)) continue;
    if (line.startsWith(`## [${number}] - `)) return /^\d{4}-\d{2}-\d{2}/.exec(line.slice(`## [${number}] - `.length))?.[0] ?? null;
  }
  return null;
}

/**
 * What this call leaves of a governed file, from `text` as its copy reads. A changelog is dated with the date the file on disk already gives the release, else the date handed in.
 * @param {string} path @param {string} text @param {string} number @param {string} date
 */
function made(path, text, number, date) {
  return path === CHANGELOG ? dateChangelog(text, number, date) : setVersion(path, text, number);
}

/**
 * Sets release `version` in the manifests and dates the changelog, whichever of the three files exist. Every file is read and judged before any is written: HEAD is on the release branch, each file is one this
 * call can make its change to, and each holds no change that no commit has, except what a stopped run of this call left. `files` is every file that exists, changed or not, and `changed` the ones this run wrote.
 * @param {string} agile the agile folder @param {string} root the project folder @param {string} version
 * @param {{branch: string, today: string, current: () => string,
 *   unsaved: (paths: string[]) => any, headText: (path: string) => any}} reads the release branch's name, the UTC date, the branch HEAD is on, the files git says differ from HEAD and a file as HEAD holds it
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
    /** @type {{path: string, text: string, utf8: boolean}[]} */
    const here = [];
    /** @type {string[]} */
    const gone = [];
    for (const path of GOVERNED) {
      const st = lstatSync(join(root, path), { throwIfNoEntry: false });
      if (st === undefined) {
        // a file HEAD still holds and the working tree lost is a change no commit has, and the commit of the others would leave it at the old version
        const head = reads.headText(path);
        if (head.ok === false) return head;
        if (head.text !== null) gone.push(path);
        continue;
      }
      let text = null;
      let utf8 = true;
      if (st.isFile()) {
        try { const raw = readFileSync(join(root, path)); text = raw.toString('utf8'); utf8 = Buffer.from(text, 'utf8').equals(raw); } catch { text = null; }
      }
      if (text === null) return no(`${path} is there but can't be read as a file`, `make ${path} a plain file, or take it out of the release by hand, then re-run; nothing was written`, 'file-unreadable');
      here.push({ path, text, utf8 });
    }
    if (gone.length > 0) {
      return no(`${gone.join(', ')} ${gone.length === 1 ? 'is' : 'are'} missing, and HEAD still holds ${gone.length === 1 ? 'it' : 'them'}`, 'restore the file or commit its removal, then re-run; nothing was written', 'unsaved-changes', gone);
    }
    /** @type {Map<string, string>} */
    const next = new Map();
    for (const f of here) {
      const got = made(f.path, f.text, number, datedAs(f.text, number) ?? reads.today);
      if (got.ok === false) return got;
      // writing the decoded text would turn bytes that aren't UTF-8 into U+FFFD
      if (!f.utf8 && got.text !== f.text) return no(`${f.path} isn't valid UTF-8, so it can't be changed without changing other bytes`, `save ${f.path} as UTF-8 and commit it, then re-run; nothing was written`, 'not-utf8', [f.path]);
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
      const date = datedAs(disk ?? '', number) ?? reads.today;
      const left = ours.some((from) => { const got = made(path, from, number, date); return got.ok && got.text === disk; });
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
