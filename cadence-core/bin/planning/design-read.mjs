// @ts-check
// planning/design-read.mjs - a Seldon design folder read from disk and parsed, with every problem in it at once; it writes nothing
'use strict';

import { readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { DESIGN_FILES, readDesign } from '../lib/seldon-design.mjs';

// some readers end a line at these and some don't, so one inside a design's text could forge a line
const LINE_BREAK_G = /\r(?!\n)|[\u2028\u2029]/g;

/**
 * One document's text, or what's wrong with it in Seldon's check's words: missing file, or cannot read and the code.
 * Exactly one of the two is null.
 * @param {string} file @returns {{text: string|null, problem: string|null}}
 */
function readDocument(file) {
  try {
    // a FIFO or a device in the folder would hold the read open forever, so only a regular file is read
    if (!statSync(file).isFile()) return { text: null, problem: 'cannot read (not a regular file)' };
    return { text: readFileSync(file, 'utf8'), problem: null };
  } catch (err) {
    const code = /** @type {any} */ (err)?.code;
    return { text: null, problem: code === 'ENOENT' ? 'missing file' : `cannot read (${code || 'no error code'})` };
  }
}

/**
 * A design folder's four documents read and parsed, with every problem in them: a file that can't be read, a line break
 * only some readers see, and what `readDesign` finds.
 * @param {string} folder @param {number} [first] the number the first epic's phase takes
 * @returns {{read: ReturnType<typeof readDesign>, issues: import('../lib/seldon-design.mjs').Issue[], texts: Record<string, string|null>}}
 */
export function readDesignFolder(folder, first = 1) {
  /** @type {import('../lib/seldon-design.mjs').Issue[]} */
  const issues = [];
  /** @type {Record<string, string|null>} */
  const texts = {};
  for (const name of DESIGN_FILES) {
    const got = readDocument(join(folder, name));
    const text = got.text;
    texts[name] = text;
    if (got.problem !== null) issues.push({ file: name, problem: got.problem });
    const lines = text === null ? []
      : [...new Set([...text.matchAll(LINE_BREAK_G)].map((m) => text.slice(0, m.index).split('\n').length))];
    if (lines.length) {
      issues.push({ file: name, problem: `a carriage return with no newline after it, or a U+2028 or U+2029 separator, on`
        + ` line${lines.length === 1 ? '' : 's'} ${lines.join(', ')} - Cadence's readers take each as a line break, so take it out` });
    }
  }
  const read = readDesign(texts, first);
  issues.push(...read.issues);
  return { read, issues, texts };
}
