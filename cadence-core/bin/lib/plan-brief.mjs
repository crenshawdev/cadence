// @ts-check
// plan-brief.mjs - the files a plan names, in its frontmatter and in its tasks
// pure, no I/O: the caller reads the plan
'use strict';

import { frontmatterBounds, normalize, readFrontmatterList, sectionSpan } from './planning-files.mjs';

/** One section's lines, heading included; empty when the heading is absent. */
function sectionSpanLines(/** @type {string[]} */ lines, /** @type {string} */ heading) {
  const { start, end } = sectionSpan(lines, heading);
  return start < 0 ? [] : lines.slice(start, end);
}

/** The plan's text after its frontmatter; with none, the whole text. */
function afterFrontmatter(/** @type {string} */ text) {
  const lines = text.split('\n');
  const bounds = frontmatterBounds(lines);
  return !bounds || bounds.close === -1 ? text : lines.slice(bounds.close + 1).join('\n');
}

/**
 * What the tasks' `Files` fields name. The value may wrap onto following indented lines, since the
 * template wraps fields; the next column-0 field or a blank line ends it.
 * @param {string[]} tasks the `## Tasks` section's lines
 * @returns {string[]}
 */
function taskFiles(tasks) {
  /** @type {string[]} */
  const out = [];
  let isInTask = false;
  for (let i = 0; i < tasks.length; i += 1) {
    if (/^### Task\s+[\d.]+/.test(tasks[i])) { isInTask = true; continue; }
    const hit = /^(?:- )?\*\*Files:\*\*(.*)$/.exec(tasks[i]);
    if (!hit || !isInTask) continue;
    let value = hit[1];
    while (i + 1 < tasks.length && /^\s+\S/.test(tasks[i + 1])) { i += 1; value += ` ${tasks[i].trim()}`; }
    out.push(...value.split(',').map((piece) => piece.trim()).filter(Boolean));
  }
  return out;
}

/** @param {string} text */
export function planPaths(text) {
  const lines = afterFrontmatter(normalize(text)).split('\n');
  const named = taskFiles(sectionSpanLines(lines, '## Tasks')).map((path) => path.replace(/^`([^`]+)`$/, '$1'));
  return [...new Set([...readFrontmatterList(text, 'files').items, ...named])];
}
