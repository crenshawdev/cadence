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
 * bounded are the flags that make the form unable to break the rule; forms are the argument shapes
 * that keep it watched, and empty watches every shape.
 * @type {ReadonlyArray<{shape: string, token: RegExp,
 *   bounded: ReadonlyArray<string>, forms: ReadonlyArray<RegExp>, why: string}>}
 */
export const BULK_SHAPES = Object.freeze([
  Object.freeze({
    shape: 'git diff',
    token: /\bgit diff\b/g,
    bounded: Object.freeze(['--stat', '--shortstat', '--numstat', '--quiet', '--name-only', '--name-status']),
    forms: Object.freeze([/\.\./, /--cached\b/]),
    why: 'the size of the response depends on the range, so callers write it to a file',
  }),
]);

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
export const BULK_OUTPUT = Object.freeze([]);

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
