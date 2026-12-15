// @ts-check
// Write each capture under its kind's heading in the Cadence queue.
'use strict';

import { readFileSync, existsSync } from 'node:fs';
import { dirname } from 'node:path';
import { sectionSpan, CAPTURE_WALK_SECTIONS } from './planning-files.mjs';
import { atomicWrite, makeDir, withPlanningFileLock } from './planning-store.mjs';

/**
 * The kind a caller may ask for and the heading it lands under. Not extensible: the three names are the walk's.
 */
export const CAPTURE_HEADINGS = {
  todo: `## ${CAPTURE_WALK_SECTIONS[0]}`,
  seed: `## ${CAPTURE_WALK_SECTIONS[1]}`,
  note: `## ${CAPTURE_WALK_SECTIONS[2]}`,
};

/** The three words `--kind` admits, in the order they are reported. */
export const CAPTURE_KINDS = Object.keys(CAPTURE_HEADINGS);

/** Start a new queue with one section for each capture kind. */
export const EMPTY_CAPTURE = CAPTURE_WALK_SECTIONS.map((s) => `## ${s}\n\n- None.\n`).join('\n');

/**
 * Render the bullet for one capture: the three shapes `skills/cad-capture/SKILL.md` used to restate in prose, kept here
 * since two statements of one format is how writer and reader drifted.
 * The text is flattened to one line: a newline would write a second line that isn't a bullet, which the walk drops.
 * @param {string} kind @param {string} text
 * @returns {string}
 */
function renderBullet(kind, text) {
  const flat = text.replace(/\s*\r?\n\s*/g, ' ').trim();
  if (kind === 'seed') return `- ${flat}`;
  if (kind === 'note') return `- ${new Date().toISOString().slice(0, 10)} ${flat}`;
  return `- [ ] ${flat}`;
}

/** The newlines that put a new section one blank line after `text`'s last line. */
const gapBefore = (text) => (text === '' || text.endsWith('\n\n') ? '' : (text.endsWith('\n') ? '\n' : '\n\n'));

/**
 * Insert `bullet` at the end of `heading`'s section body, or append the whole section when the heading is absent. The
 * heading goes in with the bullet so the bullet stays inside the walk, unlike an EOF append under whatever is last.
 * @param {string} text @param {string} heading @param {string} bullet
 * @returns {string}
 */
function insertBullet(text, heading, bullet) {
  const lines = text.split('\n');
  const { start, end } = sectionSpan(lines, heading);
  if (start < 0) {
    const sep = gapBefore(text);
    return `${text}${sep}${heading}\n\n${bullet}\n`;
  }
  // back up over the blank lines before the next section so the bullet joins the list, not the gap after it
  let at = end;
  while (at > start + 1 && lines[at - 1].trim() === '') at--;
  // an empty section has no list to join, so the bullet needs the blank line after the heading like the others
  lines.splice(at, 0, ...(at === start + 1 ? ['', bullet] : [bullet]));
  return lines.join('\n');
}

/**
 * Read a file, or null when it doesn't exist. Only ENOENT is null and everything else throws, on purpose: a catch-all
 * read an unreadable queue as absent and the caller wrote EMPTY_CAPTURE over the whole backlog under an `ok:true`.
 */
function read(file) {
  try {
    return readFileSync(file, 'utf8');
  } catch (e) {
    if (e && /** @type {any} */ (e).code === 'ENOENT') return null;
    throw e;
  }
}

// --- the guard ---------------------------------------------------------------
/**
 * How many times an overwritten bullet is re-appended before the write is called lost.
 * Breaking a stale lock can't be made ownership-safe with stat, unlink and rename, so two writers can share a section.
 * The writer verifies after release and re-appends if its bullet is gone: a concurrent write can't silently lose one.
 */
const APPEND_ATTEMPTS = 4;

/**
 * Append one bullet to `file` under its kind's heading.
 * An existing `- None.` placeholder stays, the walk reads past it.
 * @param {string} file @param {string} kind @param {string} text
 * @returns {{ok: true, bullet: string, heading: string, created: boolean}
 *   | {ok: false, reason: string, detail: string}}
 */
export function appendCapture(file, kind, text) {
  const heading = CAPTURE_HEADINGS[kind];
  if (!heading) return { ok: false, reason: 'bad-kind', detail: `unknown capture kind: ${kind}` };
  const bullet = renderBullet(kind, text);
  let created = false;
  for (let attempt = 1; attempt <= APPEND_ATTEMPTS; attempt++) {
    // spelled out: ReturnType<typeof withPlanningFileLock> erases the callback's return, so `value` would be unknown
    /** @type {{ok: true, value: boolean} | {ok: false, reason: string, detail: string}} */
    let guarded;
    try {
      // before the lock, which sits beside the target, and the `--cadence` queue's directory may not exist yet
      if (!existsSync(file)) makeDir(dirname(file));
      // read inside the lock with the write, or two writers read the same bytes and the second rename erases the first
      guarded = withPlanningFileLock(file, () => {
        const existing = read(file);
        const base = existing === null ? EMPTY_CAPTURE : existing;
        atomicWrite(file, insertBullet(base, heading, bullet));
        return existing === null;
      });
    } catch (e) {
      return { ok: false, reason: 'write-failed',
        detail: `${file}: ${e && e.message ? e.message : String(e)}` };
    }
    if (guarded.ok === false) return guarded;
    if (attempt === 1) created = guarded.value;

    // confirm after release: a read-back inside the lock passes for a writer whose bullet a second writer, let in by a
    // stale break, erases a moment later. After release it measures the state the caller is told about
    const settled = read(file);
    if (settled !== null && settled.includes(bullet)) {
      return { ok: true, bullet, heading, created };
    }
  }
  return { ok: false, reason: 'write-lost',
    detail: `${file}: the bullet was overwritten by a concurrent writer on all`
      + ` ${APPEND_ATTEMPTS} attempts - nothing was captured, and the sentence is not in the queue` };
}
