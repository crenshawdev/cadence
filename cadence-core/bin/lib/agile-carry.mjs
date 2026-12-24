// @ts-check
// agile-carry.mjs - what a switch carries out of the old path's files, and how the agile path's requirements file holds it
// pure: each file's text in, values out; it reads no disk, so the caller says where a text came from (the top of the planning folder or the archive)
'use strict';

import { ACTIVE_BULLET, idTokensIn, isRequirementId, normalize, parseRoadmapPhases, phaseCriteriaItems, sectionSpan } from './planning-files.mjs';
import { fenceScanner } from './text-util.mjs';
import { oldCaptureNames } from './agile-records.mjs';

/** The old path's files whose open work a switch copies, each archived as well, in the order the check lists them. */
export const COPIED = Object.freeze(['PROJECT.md', 'REQUIREMENTS.md', 'ROADMAP.md', 'CAPTURE.md', 'records/DECLINED.md', 'records/FILED.md']);

/** The heading over the highest ID of each prefix the old file used, which the next ID of a prefix counts past. Its presence in agile/REQUIREMENTS.md is the sign the copy was made. */
export const HIGHEST_HEADING = '## Highest IDs carried from the old path';

/** The old PROJECT.md's sections a switch carries, by the old template's headings. */
const SECTIONS = ['## What This Is', '## Core Value', '### Out of Scope', '## Constraints', '## Key Decisions'];

/** Where an ID's number starts: `XX-` of `XX-03`, `#` of `#41`. @param {string} id */
function prefixOf(id) {
  return /^(.+-|#)\d+$/.exec(id)?.[1] ?? null;
}

/** One requirement however its number is padded: XX-5 and XX-05 are one key. @param {string} id */
function keyOf(id) {
  const prefix = prefixOf(id);
  return prefix === null ? id : `${prefix}${Number(id.slice(prefix.length))}`;
}

/**
 * The highest of `ids` for each prefix, one per prefix, in the order the prefixes first come. A number that isn't a safe integer
 * can't be counted past, so it is left out.
 * @param {string[]} ids @returns {string[]}
 */
export function highestIds(ids) {
  /** @type {Map<string, {id: string, n: number}>} */
  const top = new Map();
  for (const id of ids) {
    const prefix = prefixOf(id);
    const n = prefix === null ? Number.NaN : Number(id.slice(prefix.length));
    if (prefix !== null && Number.isSafeInteger(n) && n >= (top.get(prefix)?.n ?? -1)) top.set(prefix, { id, n });
  }
  return [...top.values()].map((t) => t.id);
}

/**
 * The old REQUIREMENTS.md's still-open requirements, in file order: a bullet under `## Active` whose box isn't checked, and every
 * bullet under `## v2 Requirements`, which the old path tracked and never built. A bullet is one ACTIVE_BULLET reads whose ID
 * isRequirementId admits, outside a code fence; an ID is carried once.
 * @param {string} text @returns {{id: string, text: string}[]}
 */
export function openRequirements(text) {
  const lines = normalize(text).split('\n');
  const spans = ['## Active', '## v2 Requirements'].map((heading) => ({ heading, ...sectionSpan(lines, heading) })).filter((s) => s.start >= 0);
  const fenced = fenceScanner();
  /** @type {{id: string, text: string}[]} */
  const open = [];
  const seen = new Set();
  /** @type {{id: string, text: string} | null} the bullet the lines now being read continue */
  let last = null;
  lines.forEach((line, i) => {
    // fed every line from the top, so the fence state inside a section is the document's
    if (fenced(line)) { last = null; return; }
    const span = spans.find((s) => i > s.start && i < s.end);
    const m = span === undefined ? null : ACTIVE_BULLET.exec(line);
    if (span !== undefined && m === null && last !== null && /^\s+\S/.test(line)) {
      // indented lines under a bullet are part of it, as plan-brief reads one
      last.text = `${last.text} ${line.trim()}`.trim();
      return;
    }
    last = null;
    if (span === undefined || m === null) return;
    const id = m[1].trim();
    if (!isRequirementId(id) || seen.has(keyOf(id)) || (span.heading === '## Active' && /^-\s+\[[xX]\]/.test(line))) return;
    seen.add(keyOf(id));
    last = { id, text: line.slice(m[0].length).replace(/^:?\s*/, '').trim() };
    open.push(last);
  });
  return open;
}

/**
 * agile/REQUIREMENTS.md: the open requirements as bold bullets, which declaredIds counts as open, then the highest IDs as plain
 * `- ID` lines under their own heading, which it never counts (D-12). The heading is always written, so a later run can tell a copy made from one owed.
 * @param {{id: string, text: string}[]} open @param {string[]} highest
 */
export function renderRequirements(open, highest) {
  const bullets = open.map((r) => `- **${r.id}**${r.text === '' ? '' : `: ${r.text}`}`);
  return `# Requirements\n\n${bullets.length ? `${bullets.join('\n')}\n\n` : ''}${HIGHEST_HEADING}\n${highest.length ? `\n${highest.map((id) => `- ${id}`).join('\n')}\n` : ''}`;
}

/** Does this agile/REQUIREMENTS.md text hold the highest-numbers heading, even with nothing under it? @param {string} text */
export function hasHighest(text) {
  const fenced = fenceScanner();
  return normalize(text).split('\n').some((l) => !fenced(l) && l.trimEnd() === HIGHEST_HEADING);
}

/** The IDs listed under that heading, in file order; none for a text without it. @param {string} text @returns {string[]} */
export function readHighest(text) {
  const lines = normalize(text).split('\n');
  const fenced = fenceScanner();
  const start = lines.findIndex((l) => !fenced(l) && l.trimEnd() === HIGHEST_HEADING);
  /** @type {string[]} */
  const ids = [];
  if (start < 0) return ids;
  for (const line of lines.slice(start + 1)) {
    if (/^## /.test(line)) break;
    const id = /^- (\S+)$/.exec(line)?.[1];
    if (id !== undefined && isRequirementId(id)) ids.push(id);
  }
  return ids;
}

/**
 * A section's body in the old PROJECT.md, blank lines trimmed: to the next `## ` as the old path's reader ends one, and a `### ` one at the
 * next `### ` too, since Out of Scope sits inside Requirements. '' when it isn't there.
 * @param {string[]} lines @param {string} heading
 */
function sectionBodyOf(lines, heading) {
  const fenced = fenceScanner();
  let start = -1;
  let end = lines.length;
  for (let i = 0; i < lines.length; i++) {
    if (fenced(lines[i])) continue;
    if (start < 0) { if (lines[i].trim() === heading) start = i; continue; }
    if (/^## /.test(lines[i]) || (heading.startsWith('### ') && /^### /.test(lines[i]))) { end = i; break; }
  }
  if (start < 0) return '';
  const body = lines.slice(start + 1, end).join('\n').trimEnd();
  // the template's footer closes the file, not Key Decisions
  const footer = /\n-{3,}(?:[^\S\n]*\n)+\*Last updated:[^\n]*$/.exec(body);
  return (footer && body.endsWith('*') ? body.slice(0, footer.index) : body).replace(/^(?:[^\S\n]*\n)+/, '').trimEnd();
}

/** A carried body with any code fence it opens closed, by fenceScanner's rule: left open it would fence every heading after it. @param {string} body */
function fenceClosed(body) {
  /** @type {string | null} */
  let open = null;
  for (const line of body.split('\n')) {
    // the run can't give marks back and the info string starts at its first non-space, so a long line never backtracks
    const f = /^ {0,3}(`{3,}(?!`)|~{3,}(?!~))\s*(\S.*)?$/.exec(line);
    if (!f) continue;
    if (open === null) open = f[1];
    else if (f[1][0] === open[0] && f[1].length >= open.length && !f[2]) open = null;
  }
  return open === null ? body : `${body}\n${open}`;
}

/** agile's project file from the old PROJECT.md's sections; null when it holds none of them. @param {string} text @returns {string | null} */
export function projectText(text) {
  const lines = normalize(text).split('\n');
  const parts = SECTIONS.map((h) => ({ name: h.replace(/^#+ /, ''), body: fenceClosed(sectionBodyOf(lines, h)) })).filter((p) => p.body !== '');
  return parts.length ? `# Project\n\n## From the old path\n\n${parts.map((p) => `### ${p.name}\n\n${p.body}`).join('\n\n')}\n` : null;
}

/**
 * The phases nobody finished as backlog items, in phase order: the name and description from the phase list, and its success criteria
 * as the lines that say it's done. A phase is finished when its box is checked.
 * @param {string} text the old ROADMAP.md @returns {{name: string, outcome: string, done_when: string[]}[]}
 */
export function unfinishedPhases(text) {
  return parseRoadmapPhases(text).filter((p) => !p.checked).map((p) => {
    const name = p.name.trim() || `Phase ${p.n}`;
    return { name, outcome: p.desc.trim() || name, done_when: phaseCriteriaItems(text, p.n) };
  });
}

/**
 * The one item that keeps review findings nobody ruled on from being lost in the archive, or null when there are none.
 * @param {string[]} files where each sits once archived, from the planning folder
 * @returns {{name: string, outcome: string, done_when: string[]} | null}
 */
export function unruledItem(files) {
  if (!files.length) return null;
  return { name: `Rule on the review findings left in ${files.length} archived file${files.length === 1 ? '' : 's'}`, outcome: files.join(', '),
    done_when: ['Each finding in those files is fixed, filed or declined'] };
}

/**
 * What a switch carries, read from the old files' texts, each null for a file that isn't there. `captures` are backlog item names, `phases` are the unfinished phases as items, `requirements`
 * is agile/REQUIREMENTS.md's whole text (always, with its heading), and `project`, `declined` and `filed` are the texts to write, null when the old file carries nothing.
 * @param {Record<string, string | null>} files keyed by COPIED's names
 */
export function readCarry(files) {
  const req = files['REQUIREMENTS.md'] ?? '';
  const open = openRequirements(req);
  const highest = highestIds(idTokensIn(req).filter(isRequirementId));
  const ledger = (/** @type {string | null} */ t) => (t !== null && t.trim() !== '' ? t : null);
  return {
    captures: oldCaptureNames(files['CAPTURE.md'] ?? '', true),
    phases: unfinishedPhases(files['ROADMAP.md'] ?? ''),
    open, highest,
    requirements: renderRequirements(open, highest),
    project: projectText(files['PROJECT.md'] ?? ''),
    declined: ledger(files['records/DECLINED.md'] ?? null),
    filed: ledger(files['records/FILED.md'] ?? null),
  };
}
