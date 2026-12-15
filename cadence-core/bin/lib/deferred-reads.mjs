// @ts-check
// deferred-reads.mjs - self-verify's check 13: a reference a skill stopped @-including is still Read by name
// hand-maintained: one snapshot can't tell a removed include from one that never existed
// anchors, not a count: a file-wide quota let a relocated sentence stand in for a deleted Read
// every skill is in scope, contracts too: a subagent can't reach a reference its contract stopped including
// a row's file defaults to skills/<skill>/SKILL.md; a promoted row has no include, so its anchor is all it has
// pure: builtins only, every read guarded
'use strict';

import { readFileSync, existsSync, statSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { escapeRe } from './text-util.mjs';

/** The problem codes this rule files. */
export const CODES = Object.freeze({
  unread: 'deferred-read-unread',
  stillEager: 'deferred-read-still-eager',
  missingSkill: 'deferred-read-missing-skill',
  // not missingSkill: a row's file may name a workflow, and missingSkill would call that a missing SKILL.md
  missingFile: 'deferred-read-missing-file',
});

/**
 * One frozen register row. file is left off entirely, not set undefined, when the anchors resolve against SKILL.md.
 * @param {string} skill @param {string} reference @param {string[]} anchors
 * @param {number} read_paragraphs @param {string} [file]
 */
function row(skill, reference, anchors, read_paragraphs, file) {
  return Object.freeze({ skill, reference, anchors: Object.freeze(anchors), read_paragraphs, ...(file ? { file } : {}) });
}

/**
 * The register: one row per skill and reference a command consults but no
 * longer `@`-includes. reference is root-relative from cadence-core/.
 * anchors holds the region label (see regionLabels) of every arm that needs its own Read
 * sentence. Each row writes out read_paragraphs beside it; nothing derives one from the other.
 * file is optional: the surface the anchors resolve against, default skills/<skill>/SKILL.md.
 * @type {ReadonlyArray<{skill: string, reference: string,
 *   anchors: readonly string[], read_paragraphs: number, file?: string}>}
 */
export const DEFERRED_READS = Object.freeze([
  row('cad-land', 'workflows/land-release.md', ['2'], 1),
  row('cad-land', 'workflows/land-unattended.md', ['5'], 1),
  row('cad-land', 'workflows/land-publish.md', ['5'], 1),
  row('cad-land', 'workflows/land-after.md', ['6'], 1),
  row('cad-plan-review', 'references/review-triggers.md', ['2'], 1),
  row('cad-debug', 'references/recall.md', ['Finding the cause/1'], 1, 'cadence-core/workflows/debug.md'),
  row('cad-executor-contract', 'references/worktree-executor.md', ['before_you_start'], 1),
  row('cad-executor-contract', 'references/lean-build.md', ['before_you_start'], 1),
  // one site: the route, the walk's pick and the menu are three doors into the one section
  row('cad-config', 'workflows/config-surfaces.md', ['Risk surfaces (`--surfaces`)'], 1, 'cadence-core/workflows/config.md'),
  row('cad-config', 'workflows/config-testing.md', ['Testing policy (`--testing`)'], 1, 'cadence-core/workflows/config.md'),
  // two arms, one file: each arm keeps its own Read so a deleted one fails on its own
  row('cad-config', 'workflows/config-roles.md',
    ['Roles interview (`--roles`)', 'Stakes migration'], 2, 'cadence-core/workflows/config.md'),
  row('cad-config', 'workflows/config-review.md', ['Review provider setup'], 1, 'cadence-core/workflows/config.md'),
  // one row per reading file and section, so deleting one Read fails on its own
  row('cad-next', 'workflows/build-unfinished.md', ['wave'], 1, 'cadence-core/workflows/build.md'),
  row('cad-next', 'workflows/build-plan.md', ['wave'], 1, 'cadence-core/workflows/build.md'),
  row('cad-next', 'workflows/build-wave.md', ['side-by-side'], 1, 'cadence-core/workflows/build.md'),
  row('cad-next', 'workflows/build-review.md', ['one-at-a-time(3)'], 1, 'cadence-core/workflows/build.md'),
  row('cad-next', 'workflows/build-check.md', ['one-at-a-time(5)'], 1, 'cadence-core/workflows/build.md'),
  // a section that hands off to another section has its own row: a run reaches it without passing the core's Read
  row('cad-next', 'workflows/build-wave.md', ['unmerged'], 1, 'cadence-core/workflows/build-unfinished.md'),
  row('cad-next', 'workflows/build-review.md', ['reviews-owed'], 1, 'cadence-core/workflows/build-unfinished.md'),
  row('cad-next', 'workflows/build-check.md', ['finish'], 1, 'cadence-core/workflows/build-unfinished.md'),
  row('cad-next', 'workflows/build-review.md', ['handed-back', 'reviews'], 2, 'cadence-core/workflows/build-wave.md'),
  row('cad-next', 'workflows/build-check.md', ['handed-back', 'reviews(4)'], 2, 'cadence-core/workflows/build-wave.md'),
  row('cad-next', 'workflows/build-review.md', ['fix'], 1, 'cadence-core/workflows/build-check.md'),
  row('cad-next', 'workflows/review-landing.md', ['standing', 'not-right'], 2, 'cadence-core/workflows/review.md'),
  row('cad-next', 'workflows/review-fix.md', ['not-right'], 1, 'cadence-core/workflows/review.md'),
  row('cad-next', 'workflows/review-fix.md', ['Choosing again'], 1, 'cadence-core/workflows/review-landing.md'),
]);

/** Sentences split on a terminator plus whitespace, a heuristic: one before markup (.** or .md) does not split. */
function sentences(text) {
  return text.split(/(?<=[.!?])\s+/);
}

/** A block tag on a line of its own: `<tag>` or `<tag key="value" ...>`. */
const OPEN_RE = /^<([a-z_]+)((?:\s+[a-z_-]+="[^"]*")*)\s*>\s*$/;
/** Its close: `</tag>`. `/` is outside `[a-z_]`, so OPEN_RE never matches one. */
const CLOSE_RE = /^<\/([a-z_]+)>\s*$/;
/** The `name=` attribute a `<step name="x">` carries, which becomes its label. */
const NAME_ATTR_RE = /\bname="([^"]*)"/;
/**
 * A markdown heading, level 2 and deeper. An H1 is skipped on purpose: it's
 * the document title and would prefix every label in its file.
 * The title group is written so a long run of spaces can't make it backtrack;
 * the second branch keeps the old result for a whitespace-only title.
 */
const HEADING_RE = /^(#{2,6})\s+(\S(?:.*\S)?|[^\S\n\r\u2028\u2029](?=[\n\r\u2028\u2029]*$))\s*$/;

/**
 * Label the region a line belongs to from structure alone, so rewriting a sentence can't move an anchor.
 * A block tag on its own line opens a frame, labelled by its name= value, null for process, else the tag name.
 * Outside a frame, headings build a path (## replaces it, deeper levels extend it), joined by /.
 * A column-0 n. adds a numbered step and an indented **(x) a lettered arm.
 * Frames win over headings, and a close pops only a matching top, or a step close turns process off for good.
 * A bare n is emitted only inside a null-labelled frame, or two regions could both be "3". Matching is exact.
 * @param {string} text
 * @returns {(line: number) => string|null} region label per 0-based line index
 */
export function regionLabels(text) {
  const lines = text.split('\n');
  /** @type {(string|null)[]} */
  const labels = [];
  /** @type {{tag: string, label: string|null}[]} the open block frames */
  const stack = [];
  /** @type {string[]} the heading path, index 0 = level 2, index 1 = level 3, ... */
  const path = [];
  let item = null;
  let arm = null;
  for (const line of lines) {
    const open = OPEN_RE.exec(line);
    const close = CLOSE_RE.exec(line);
    if (open) {
      const named = NAME_ATTR_RE.exec(open[2] || '');
      stack.push({
        tag: open[1],
        label: named ? named[1] : (open[1] === 'process' ? null : open[1]),
      });
      // a new block ends the previous block's numbering, so a second 1. can't inherit the first block's arm
      item = null;
      arm = null;
      labels.push(null);
      continue;
    }
    if (close) {
      if (stack.length && stack[stack.length - 1].tag === close[1]) stack.pop();
      item = null;
      arm = null;
      labels.push(null);
      continue;
    }
    // headings only count outside every block, so block frames win
    const heading = stack.length ? null : HEADING_RE.exec(line);
    if (heading) {
      const level = heading[1].length;
      path.length = level - 2;
      path[level - 2] = heading[2];
      // a new heading ends the previous one's numbering, or lines under it would inherit item 6 from the walk above
      item = null;
      arm = null;
      labels.push(null);
      continue;
    }
    const itemM = /^(\d+)\.\s/.exec(line);
    if (itemM) {
      item = itemM[1];
      arm = null;
    } else {
      const armM = /^\s+\*\*\(([a-z])\)/.exec(line);
      if (armM) arm = armM[1];
    }
    const frame = stack.length ? stack[stack.length - 1] : null;
    let label;
    if (!frame) {
      // filtered, not joined raw: a skipped level (## then ####) leaves a hole that renders as an empty path segment
      const kept = path.filter((s) => s !== undefined);
      const p = kept.length ? kept.join('/') : null;
      label = p && item ? `${p}/${item}` : p;
    } else if (frame.label === null) label = item;
    else label = item ? `${frame.label}(${item})` : frame.label;
    labels.push(label && arm ? `${label}(${arm})` : (label ?? null));
  }
  return (i) => labels[i] ?? null;
}

/**
 * Every deferred-read issue under root, one entry per failing register row.
 * An absent skills/ contributes nothing: a --root fixture with its own tiny surface set isn't an
 * install with a missing skill. A row's file degrades the same way: an absent parent directory is a
 * partial fixture, while a parent that exists with the file missing or unreadable is a break.
 * @param {string} root
 * @param {ReadonlyArray<{skill: string, reference: string,
 *   anchors: readonly string[], read_paragraphs: number, file?: string}>} [rows]
 * @returns {{kind: string, file: string, detail: string}[]}
 */
export function deferredReadIssues(root, rows = DEFERRED_READS) {
  const skillsDir = join(root, 'skills');
  if (!existsSync(skillsDir)) return [];
  const issues = [];
  for (const row of rows) {
    const rel = `skills/${row.skill}/SKILL.md`;
    const file = join(skillsDir, row.skill, 'SKILL.md');
    // a skill dir this root lacks is out of scope like an absent skills/; one with no readable SKILL.md is a break
    if (!existsSync(join(skillsDir, row.skill))) continue;
    let text = null;
    try {
      if (statSync(file).isFile()) text = readFileSync(file, 'utf8');
    } catch { /* reported as missingSkill below */ }
    if (text === null) {
      issues.push({
        kind: CODES.missingSkill,
        file: rel,
        detail: `register names ${row.reference} deferred out of ${row.skill}, but that SKILL.md is absent or unreadable`,
      });
      continue;
    }
    const full = `\${CLAUDE_PLUGIN_ROOT}/cadence-core/${row.reference}`;
    if (new RegExp(`^@${escapeRe(full)}\\s*$`, 'm').test(text)) {
      issues.push({
        kind: CODES.stillEager,
        file: rel,
        detail: `${row.reference} is registered as deferred out of ${row.skill} but is still an @-include there - correct the register or drop the include`,
      });
    }
    // anchors resolve against the SKILL.md already read, or against a row's own file, read with the same guard
    let anchorRel = rel;
    let anchorText = text;
    if (row.file && row.file !== rel) {
      anchorRel = row.file;
      const anchorFile = join(root, ...row.file.split('/'));
      // an absent parent directory is a partial fixture, like an absent skill directory above
      if (!existsSync(dirname(anchorFile))) continue;
      anchorText = null;
      try {
        if (statSync(anchorFile).isFile()) anchorText = readFileSync(anchorFile, 'utf8');
      } catch { /* reported as missingFile below */ }
      if (anchorText === null) {
        issues.push({
          kind: CODES.missingFile,
          file: anchorRel,
          detail: `register anchors ${row.reference}, deferred out of ${row.skill}, in ${row.file} - but that file is absent or unreadable`,
        });
        continue;
      }
    }
    // per anchor, never file-wide: each anchor's lines split into sentences alone, so a Read elsewhere can't answer
    const labelOf = regionLabels(anchorText);
    /** @type {Map<string, string[]>} */
    const byRegion = new Map();
    anchorText.split('\n').forEach((line, i) => {
      const label = labelOf(i);
      if (label === null) return;
      const acc = byRegion.get(label);
      if (acc) acc.push(line);
      else byRegion.set(label, [line]);
    });
    const missing = row.anchors.filter((anchor) => {
      const lines = byRegion.get(anchor);
      if (!lines) return true; // the arm itself is gone
      return !sentences(lines.join('\n'))
        .some((s) => s.includes(full) && /\bRead\b/.test(s));
    });
    if (missing.length) {
      issues.push({
        kind: CODES.unread,
        file: anchorRel,
        detail: `${row.reference} is deferred out of ${row.skill} but step(s) ${missing.join(', ')} carry no sentence that both names its full \${CLAUDE_PLUGIN_ROOT} path and says Read - a de-preloaded reference that arm never Reads is unreachable from it (${row.anchors.length - missing.length} of ${row.anchors.length} anchors satisfied)`,
      });
    }
  }
  return issues;
}
