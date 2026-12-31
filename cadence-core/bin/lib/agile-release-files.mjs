// @ts-check
// agile-release-files.mjs - a release's version goes into the manifests git tracks, and the changelog's Unreleased entries move under a dated heading
// every file is read and judged before any is written
'use strict';

import { lstatSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { boundedRun } from './bounded-run.mjs';
import { atomicWrite } from './planning-store.mjs';
import { fenceScanner } from './text-util.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint: string}} Refused */

/** A version is a folder name and a tag, so it holds nothing a path or git would read as more, nor what git refuses in a tag. */
const VERSION = /^[0-9A-Za-z][0-9A-Za-z._+-]{0,63}$/;

/** @param {string} v */
export function tagSafeVersion(v) {
  return VERSION.test(v) && !v.includes('..') && !v.endsWith('.') && !v.endsWith('.lock');
}

/** The files a release governs, from the project folder. */
export const GOVERNED = ['.claude-plugin/plugin.json', 'package.json', 'CHANGELOG.md'];
const CHANGELOG = 'CHANGELOG.md';

/** /cad-release says these as "because <detail>. <hint>, then run /cad-release again", so neither ends with a full stop. @param {string} detail @param {string} hint @param {string} reason @returns {Refused} */
const no = (detail, hint, reason) => ({ ok: false, reason, detail, hint });

/**
 * `text` with the top-level `version` string set to `number`, and no other byte changed: the value's span is found by walking the JSON, never by printing it again.
 * @param {string} file @param {string} text @param {string} number @returns {{ok: true, text: string} | Refused}
 */
function setVersion(file, text, number) {
  const bad = (/** @type {string} */ why) => no(`${file} ${why}`, `Fix ${file} and commit it`, 'bad-manifest');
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
    return no(`${CHANGELOG} has neither an "## [Unreleased]" heading nor a section for ${number}`, 'Add an "## [Unreleased]" heading with the entries under it and commit it', 'changelog-no-heading');
  }
  if (loose === 0 && filed === 0) {
    return no(`${CHANGELOG} has no entries for ${number}`, 'Add them under Unreleased and commit them', 'changelog-empty');
  }
  if (own >= 0 && loose > 0) {
    return no(`${CHANGELOG} has a section for ${number} and ${loose} line${loose === 1 ? '' : 's'} of entries still under Unreleased, which would be left out`, `Move them under the ${number} section and commit the change`, 'changelog-entries-left');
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

/**
 * Sets release `number` in the manifests and dates the changelog, whichever of the three git tracks. Every file is read and judged before any is written.
 * `files` is every one of them that's there, and `changed` the ones this run wrote.
 * @param {string} root the project folder @param {string} number the version without its v @param {string} today
 * @returns {{ok: true, files: string[], changed: string[]} | Refused}
 */
export function releaseFiles(root, number, today) {
  if (!tagSafeVersion(number)) return no(`${JSON.stringify(number)} is not a version git takes as a tag`, 'Use one like 1.0.0', 'bad-version');
  const tracked = boundedRun('git', ['ls-files', '-z', '--', ...GOVERNED], { cwd: root, timeout: 10000 });
  if (!tracked.ok) return no("git couldn't say which of the release's files it tracks", "Check that this is the project's repository", 'git-failed');
  const theirs = tracked.stdout.split('\0');
  /** @type {{path: string, was: string, text: string}[]} */
  const writes = [];
  /** @type {string[]} */
  const files = [];
  for (const path of GOVERNED.filter((one) => theirs.includes(one))) {
    const st = lstatSync(join(root, path), { throwIfNoEntry: false });
    // one that's tracked and gone has nothing to set
    if (st === undefined) continue;
    /** @type {Buffer | null} */
    let raw = null;
    if (st.isFile()) {
      try { raw = readFileSync(join(root, path)); } catch { raw = null; }
    }
    if (raw === null) return no(`${path} can't be read as a file`, 'Make it a plain file and commit it', 'file-unreadable');
    const was = raw.toString('utf8');
    const got = path === CHANGELOG ? dateChangelog(was, number, today) : setVersion(path, was, number);
    if (got.ok === false) return got;
    files.push(path);
    if (got.text === was) continue;
    // writing the decoded text would turn bytes that aren't UTF-8 into U+FFFD
    if (!Buffer.from(was, 'utf8').equals(raw)) return no(`${path} isn't valid UTF-8, so changing it would change other bytes too`, 'Save it as UTF-8 and commit it', 'not-utf8');
    writes.push({ path, was, text: got.text });
  }
  /** @type {typeof writes} */
  const written = [];
  try {
    for (const one of writes) {
      atomicWrite(join(root, one.path), one.text);
      written.push(one);
    }
  } catch (e) {
    // all or none, so what did get written goes back
    for (const one of written) {
      try { atomicWrite(join(root, one.path), one.was); } catch { /* the first failure is the one to tell */ }
    }
    return no(`a release file couldn't be written: ${/** @type {any} */ (e)?.message}`, 'Fix that', 'write-failed');
  }
  return { ok: true, files, changed: written.map((one) => one.path) };
}
