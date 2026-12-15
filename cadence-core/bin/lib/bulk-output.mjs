// @ts-check
// bulk-output.mjs - every prose site that prescribes a bulk-response tool call, and self-verify's check 20 over them
// the rule is in references/conventions.md, where it's stated once
// hand-maintained, because bulk is a measurement the prose can't show: a large and a small call look identical
// keyed on surface, shape and call; a row outlives its occurrence, so the inline form returning is a regression
// an invocation, not a mention; git diff with a bounding flag, or neither a range nor --cached, is excluded
// one line at a time with no continuations joined, and a redirect needs whitespace before the >
'use strict';

/** The problem codes this rule files. */
export const CODES = Object.freeze({
  // the register says this site owes the file transport and prescribes the call with its output in the transcript
  inline: 'bulk-output-inline',
  // a prescribed watched call no register row classifies
  unregistered: 'bulk-output-unregistered',
  // the scan can't delimit the occurrence, and no row for that surface and shape settles it
  unclear: 'bulk-output-unclear',
});

/**
 * The watched call shapes: measured over the byte threshold in
 * references/conventions.md or, for git diff, unbounded by construction.
 * seam is the token that must also be on the line for an occurrence to be an invocation and not a
 * sentence about one (null needs none); bounded are the flags that make the form unable to break the
 * rule; forms are the argument shapes that keep it watched, and empty watches every shape.
 * @type {ReadonlyArray<{shape: string, token: RegExp, seam: string|null,
 *   bounded: ReadonlyArray<string>, forms: ReadonlyArray<RegExp>, why: string}>}
 */
export const BULK_SHAPES = Object.freeze([
  Object.freeze({
    shape: 'trace render',
    token: /\btrace\s+render\b/g,
    seam: 'planning.mjs',
    bounded: Object.freeze([]),
    forms: Object.freeze([]),
    why: 'measured 68,044 B unscoped and 14,857 B scoped on this repository, 2026-08-17 - the largest response any Cadence prose prescribes',
  }),
  Object.freeze({
    shape: 'recall',
    token: /\brecall\b/g,
    seam: 'planning.mjs',
    bounded: Object.freeze([]),
    forms: Object.freeze([]),
    why: 'measured 8,617 B on this repository, 2026-08-17 - UNDER the threshold, and watched anyway because it is the second-largest seam response in the tree and its size is a property of the corpus rather than of the call',
  }),
  Object.freeze({
    shape: 'config catalog',
    token: /\bcatalog\b/g,
    seam: 'config.mjs',
    bounded: Object.freeze([]),
    forms: Object.freeze([]),
    why: 'measured 60,763 B on a template repository, 2026-11-08 - every setting\'s label, text and value in force, which the sentence match reads from a file',
  }),
  Object.freeze({
    shape: 'git diff',
    token: /\bgit diff\b/g,
    seam: null,
    bounded: Object.freeze(['--stat', '--shortstat', '--numstat', '--quiet', '--name-only', '--name-status']),
    forms: Object.freeze([/\.\./, /--cached\b/]),
    why: 'the size of the response depends on the range, so callers write it to a file',
  }),
]);

/**
 * One frozen register row. A row with no reason has no reason key at all, not one set undefined.
 * @param {string} surface @param {string} shape @param {string} call @param {number|'unbounded'} bytes
 * @param {string} measured @param {'redirect'|'file'|'none'} transport @param {string} [reason]
 */
function site(surface, shape, call, bytes, measured, transport, reason) {
  return Object.freeze({ surface, shape, call, bytes, measured, transport, ...(reason === undefined ? {} : { reason }) });
}

// every recall and git diff figure was taken on 2026-08-17, so their builders fix the date
/** @param {string} surface @param {string} call @param {string} reason */
const recallSite = (surface, call, reason) => site(surface, 'recall', call, 8617, '2026-08-17', 'none', reason);
/** @param {string} surface @param {string} call @param {'redirect'|'file'|'none'} transport @param {string} [reason] */
const gitDiffSite = (surface, call, transport, reason) => site(surface, 'git diff', call, 'unbounded', '2026-08-17', transport, reason);

/**
 * The register: one row per examined site. surface is a root-relative POSIX path, shape the watched shape's id, call
 * the call as written with any redirect stripped, bytes the measured response size or 'unbounded' where the range
 * sets it, measured the date of that figure.
 * transport is how the site meets the rule: redirect (on the call's own line, the only value the scan enforces), file
 * (the output reaches a file but the destination is in prose off the call's line), none (no transport owed).
 * reason is required on every row that isn't redirect, because an unexplained exemption looks like an oversight.
 * @type {ReadonlyArray<{surface: string, shape: string, call: string,
 *   bytes: number|'unbounded', measured: string,
 *   transport: 'redirect'|'file'|'none', reason?: string}>}
 */
export const BULK_OUTPUT = Object.freeze([
  recallSite('cadence-core/workflows/debug.md', "recall '<words from the symptom>'",
    'under the 10,000-byte threshold, and the step uses the hits themselves'),
  recallSite('cadence-core/references/recall.md', 'recall "<terms>"',
    'the reference shows what one call answers, and it is under the threshold'),

  site('cadence-core/workflows/config-menu.md', 'config catalog', 'catalog', 60763, '2026-11-08', 'redirect'),

  gitDiffSite('cadence-core/references/review-triggers.md', 'git diff <base>..<head>', 'none',
    'the command a reviewer runs in its own context, so the diff never reaches this transcript'),
]);

/** Whitespace, then `>` or `>>`, then something: a redirect, not a placeholder. */
const REDIRECT_RE = /\s>>?\s*\S/;
/** The first non-space character after a call, when the call is only NAMED. */
const NAMED_RE = /^[`,.;:)\]!?]/;

/**
 * What follows one occurrence of a shape's token on its line.
 * @param {string} rest the line from just past the token to its end
 * @returns {{form: 'call', args: string, redirected: boolean}
 *   | {form: 'unclear', why: string} | {form: 'named'}}
 */
function following(rest) {
  if (rest.trim() === '' || rest.trim() === '\\') {
    return { form: 'unclear', why: 'the call ends its line, so its arguments are on another one' };
  }
  if (NAMED_RE.test(rest)) return { form: 'named' };
  // inside inline code a call ends at the closing backtick; in a fenced block it runs to the end of the line
  const span = rest.split('`')[0];
  if (span.trim() === '') return { form: 'named' };
  const redirected = REDIRECT_RE.test(span);
  const args = (redirected ? span.slice(0, span.search(REDIRECT_RE)) : span);
  return { form: 'call', args: args.replace(/\s+/g, ' ').trimEnd(), redirected };
}

/**
 * Every bulk-output issue in one prose surface.
 *
 * @param {string} surface root-relative POSIX path, as self-verify reports it
 * @param {string} text the surface's contents
 * @param {ReadonlyArray<{surface: string, shape: string, call: string,
 *   bytes: number|'unbounded', measured: string,
 *   transport: 'redirect'|'file'|'none', reason?: string}>} [rows]
 * @returns {{kind: string, file: string, detail: string}[]}
 */
export function bulkOutputIssues(surface, text, rows = BULK_OUTPUT) {
  const here = rows.filter((r) => r.surface === surface);
  const issues = [];
  for (const line of text.split('\n')) {
    for (const shape of BULK_SHAPES) {
      if (shape.seam && !line.includes(shape.seam)) continue;
      for (const m of line.matchAll(shape.token)) {
      const seen = following(line.slice(m.index + m[0].length));
      if (seen.form === 'named') continue;
      const forShape = here.filter((r) => r.shape === shape.shape);
      if (seen.form === 'unclear') {
        // The register is the authority; the scan is only how it is applied.
        // a call registered with no arguments is whole here, and it has lost its redirect
        if (forShape.some((r) => r.transport === 'redirect' && r.call === m[0])) {
          issues.push({ kind: CODES.inline, file: surface,
            detail: `\`${m[0]}\` is registered as riding a scratch file and this line prescribes it with the output in the transcript - restore the redirect and the targeted read-back (cadence-core/references/conventions.md states the rule)` });
          continue;
        }
        if (forShape.length) continue;
        issues.push({ kind: CODES.unclear, file: surface,
          detail: `\`${shape.shape}\` is prescribed where the scan cannot delimit it (${seen.why}) and no register row for \`${shape.shape}\` in this surface settles it - add the row rather than leaving the site unreadable` });
        continue;
      }
      const call = `${m[0].replace(/\s+/g, ' ')}${seen.args ? ` ${seen.args.trimStart()}` : ''}`;
      // a form its own flags already bound can't break the rule, and a shape whose
      // watched forms these arguments miss isn't the call this register is about
      if (shape.bounded.some((f) => new RegExp(`${f}\\b`).test(seen.args))) continue;
      if (shape.forms.length && !shape.forms.some((f) => f.test(seen.args))) continue;
      const matched = forShape.filter((r) => r.call === call);
      if (!matched.length) {
        issues.push({ kind: CODES.unregistered, file: surface,
          detail: `\`${call}\` is classified by no row in lib/bulk-output.mjs - register it with its measured response size, or out of scope with the reason, before the prose ships` });
        continue;
      }
      if (!seen.redirected && matched.some((r) => r.transport === 'redirect')) {
        issues.push({ kind: CODES.inline, file: surface,
          detail: `\`${call}\` is registered as riding a scratch file and this line prescribes it with the output in the transcript - restore the redirect and the targeted read-back (cadence-core/references/conventions.md states the rule)` });
      }
      }
    }
  }
  return issues;
}
