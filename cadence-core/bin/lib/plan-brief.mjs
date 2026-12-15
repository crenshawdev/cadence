// @ts-check
// plan-brief.mjs - a story's brief: the parts of its plan an executor reads, composed from the texts it is handed
// pure, no I/O and no clock: the caller reads the records and writes the result, so the same texts give the same bytes
// the plan's sections go in word for word, because a paraphrase is a second statement of what "done" means
'use strict';

import { frontmatterBounds, normalize, readFrontmatterList, sectionSpan } from './planning-files.mjs';

// the plan sections an executor builds from, in the order the plan template writes them; `## Notes` stays out
const SECTIONS = ['## Goal', '## Must be true when done', '## Context', '## Tasks'];

/** One section as the plan wrote it, heading line included, trailing blank lines dropped; null when absent. */
function sectionText(/** @type {string[]} */ lines, /** @type {string} */ heading) {
  const { start, end } = sectionSpan(lines, heading);
  if (start < 0) return null;
  let stop = end;
  while (stop > start + 1 && lines[stop - 1].trim() === '') stop -= 1;
  return lines.slice(start, stop).join('\n');
}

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

/** A plan text's "Must be true when done" section as written, heading included, frontmatter and all else left out; null when it has none. @param {string} planText */
export function planTruths(planText) {
  return sectionText(afterFrontmatter(normalize(planText)).split('\n'), '## Must be true when done');
}

// measured over 27 plans: the largest word-for-word parts came to 24,492 B, so it fits with about 8 KB spare
const CEILING = 32 * 1024;

/**
 * @typedef {object} StoryBrief what the story's record and its item hold beside the plan text
 * @property {string[]} lease the record's `files`: the lease, whatever the plan's own frontmatter names
 * @property {Map<string, string>} decisions the spine decisions the story's item holds, each one's lines by id
 * @property {string} source where those decisions are held, as a refusal names it
 * @property {string[]} [standing] the standing rules' section, heading to last line, when the project holds a rule; it is counted against the ceiling like every other part
 */

/**
 * The entries of a task field, with the task they sit under. The value may wrap onto following
 * indented lines, since the template wraps fields; the next column-0 field or a blank line ends it.
 * @param {string[]} tasks the `## Tasks` section's lines
 * @param {'Files' | 'Decisions'} field
 * @returns {{task: string, entry: string}[]}
 */
function taskEntries(tasks, field) {
  /** @type {{task: string, entry: string}[]} */
  const out = [];
  let task = '';
  for (let i = 0; i < tasks.length; i += 1) {
    const heading = /^### Task\s+([\d.]+)/.exec(tasks[i]);
    if (heading) { task = heading[1]; continue; }
    const hit = /^(?:- )?\*\*(Files|Decisions):\*\*(.*)$/.exec(tasks[i]);
    if (!hit || hit[1] !== field || task === '') continue;
    let value = hit[2];
    while (i + 1 < tasks.length && /^\s+\S/.test(tasks[i + 1])) { i += 1; value += ` ${tasks[i].trim()}`; }
    for (const piece of value.split(',')) {
      if (piece.trim() !== '') out.push({ task, entry: piece.trim() });
    }
  }
  return out;
}

/** @param {string} text */
export function planPaths(text) {
  const lines = afterFrontmatter(normalize(text)).split('\n');
  const tasks = taskEntries(sectionSpanLines(lines, '## Tasks'), 'Files');
  return [...new Set([...readFrontmatterList(text, 'files').items,
    ...tasks.map(({ entry }) => entry.replace(/^`([^`]+)`$/, '$1'))])];
}

/**
 * The spine decisions a plan's tasks name, each once in first-named order, or the refusal naming every entry the story's
 * item doesn't hold. A spine decision's id has its own shape, so only holding it counts.
 * @param {string[]} taskLines the `## Tasks` section's lines @param {Map<string, string>} decisions each decision's lines, by id
 * @param {string} planFile @param {string} source where the decisions are held, as a refusal names it
 * @returns {{ok: true, lines: string[]} | {ok: false, detail: string, hint: string}}
 */
function citedDecisions(taskLines, decisions, planFile, source) {
  const named = taskEntries(taskLines, 'Decisions');
  const bad = named.filter((n) => !decisions.has(n.entry));
  if (bad.length) {
    return { ok: false,
      detail: bad.map((n) => `${planFile} Task ${n.task} names ${n.entry}, which is not in ${source}`).join('; '),
      hint: `fix each Decisions entry in ${planFile} to an id from ${source}, or drop the entry, then re-run` };
  }
  return { ok: true, lines: [...new Set(named.map((n) => /** @type {string} */ (decisions.get(n.entry))))] };
}

/**
 * @param {object} p
 * @param {string} p.planFile what a refusal calls the plan
 * @param {string} p.planRel the story record's path from the repository root
 * @param {string} p.planText
 * @param {string|null} [p.mainRoot] the main tree's root: the head names the record by its absolute path under it, for an executor in a worktree that lacks an ignored `.planning/`
 * @param {StoryBrief} p.story
 * @returns {{ok: true, text: string, bytes: number} | {ok: false, detail: string, hint: string}}
 */
export function composeBrief({ planFile, planRel, planText, mainRoot = null, story }) {
  const lines = afterFrontmatter(normalize(planText)).split('\n');
  if (sectionText(lines, '## Tasks') === null) {
    return { ok: false, detail: `${planFile} has no ## Tasks section, so there is nothing to brief`,
      hint: `write ${planFile}'s tasks under a ## Tasks heading, then re-run` };
  }
  const at = (/** @type {string} */ rel) => (mainRoot === null ? rel : `${mainRoot.replace(/\/+$/, '')}/${rel}`);
  const cited = citedDecisions(sectionSpanLines(lines, '## Tasks'), story.decisions, planFile, story.source);
  if (cited.ok === false) return cited;

  /** @type {string[]} */
  const out = [lines.find((l) => l.startsWith('# ')) ?? `# ${planFile}`, ''];
  out.push(`This brief stands in for \`${at(planRel)}\`, the story's record, whose \`plan\` field holds the plan. Any of it the project has is still there to open when the brief doesn't settle something.`);
  out.push(`Where your contract speaks of the plan file your dispatch names, \`${at(planRel)}\` is the one meant. Where it says to read that file, reading this brief covers it: the plan's goal, truths, context and tasks are all below, and the story's \`files\` list is its lease.`, '');
  out.push("The story's lease, its `files` as its record lists them:", '', 'files:', ...story.lease.map((f) => `  - ${f}`), '');
  for (const heading of SECTIONS) {
    const s = sectionText(lines, heading);
    if (s !== null) out.push(s, '');
  }
  if (cited.lines.length) out.push('## Decisions the tasks name', '', ...cited.lines, '');
  if (story.standing?.length) out.push(...story.standing, '');
  const text = out.join('\n').replace(/\n+$/, '\n');
  const bytes = Buffer.byteLength(text);
  if (bytes > CEILING) {
    return { ok: false, detail: `${planFile}'s brief is ${bytes} bytes, over the ${CEILING}-byte ceiling, and nothing in it can be cut`,
      hint: `shorten ${planFile} so its brief fits, then re-run` };
  }
  return { ok: true, text, bytes };
}
