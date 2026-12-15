// @ts-check
// text-transport.mjs - every prose site that hands a seam free text, and self-verify's check 19 over them
// the rule is in references/conventions.md: agent or repo text reaches a seam as a path, since "$(...)" runs first
// Each row records where the text comes from.
// keyed on surface, flag and value because line numbers rot; an unclassified site is reported, never passed
// only a quoted value right after the flag prescribes anything; what the scan can't delimit needs a row
// pure: no disk or emit; the caller owns the walk and the envelope
'use strict';

/** The problem codes this rule files. */
export const CODES = Object.freeze({
  // the register says this value is caller-derived and the site still prescribes it inline
  inline: 'text-transport-inline',
  // a prescribed value no register row classifies at all
  unregistered: 'text-transport-unregistered',
  // the scan can't classify the occurrence, and no row for that surface and flag settles it
  unclear: 'text-transport-unclear',
});

/** Free-text flags with a matching --<field>-file flag. */
export const TEXT_FLAGS = Object.freeze(['detail', 'text', 'why']);

/**
 * One register row. The named fields are the keys, written in the order the register has always carried them, and
 * the row comes back frozen. `reason` is a key only when one is given.
 * @param {{surface: string, flag: string, value: string, derived: boolean, reason?: string}} f
 */
const row = ({ surface, flag, value, derived, reason }) => Object.freeze(
  reason === undefined ? { surface, flag, value, derived } : { surface, flag, value, derived, reason });

/**
 * The register: one row per examined site. surface is a root-relative POSIX path, flag the flag as
 * written (-m for the git tag site), value the text the site passes between its quotes verbatim,
 * derived the classification, and reason the justification every non-derived row needs.
 * derived: true doesn't mean the site is broken, only that the value is the caller's and must reach
 * the seam as a path. Converted rows keep it and just stop matching an inline occurrence.
 * @type {ReadonlyArray<{surface: string, flag: string, value: string,
 *   derived: boolean, reason?: string}>}
 */
export const TEXT_TRANSPORT = Object.freeze([
  row({
    surface: 'cadence-core/references/review-record.md', flag: '--detail', value: '<trigger>: <n> survivors; voices <the reviewers that actually ran>', derived: true,
  }),

  row({
    surface: 'cadence-core/references/triage-gate-blocking.md', flag: '--detail', value: '<trigger>', derived: false,
    reason: 'a trigger name, drawn from the closed set config.schema.json declares under review.triggers.<t> - the same class of value D-01 puts out of scope at an enum-validated flag',
  }),

  // The planner's `## STORY TOO BIG` reason travels by --why-file. Only the task count and ceiling go inline.
  row({
    surface: 'cadence-core/workflows/build-plan.md', flag: '--why', value: "<the plan's tasks against the ceiling>", derived: false,
    reason: "the workflow composes this from two whole numbers the story size call answered, the plan's task count and the ceiling, so nothing the planner or the repository wrote reaches the shell word",
  }),

  row({
    surface: 'skills/cad-capture/SKILL.md', flag: '--text', value: '<text>', derived: false,
    reason: 'the skill shows <text> as a placeholder inside the capture file and passes its path with --text-file',
  }),

  // The tag message is the version from the manifest, passed to git tag by file.
  row({ surface: 'skills/cad-land/SKILL.md', flag: '-m', value: '<version>', derived: true }),
]);

/** A watched flag, followed by neither another flag character nor a letter. */
const FLAG_RE = new RegExp(`--(?:${TEXT_FLAGS.join('|')})(?![a-z0-9-])`, 'g');
/** `-m` on a `git tag` line, which is the only line where it carries a label. */
const TAG_M_RE = /\bgit tag\b[^\n]*?(-m)(?![a-z0-9-])/g;

/**
 * What follows a flag on its own line: a delimited value, an undelimitable one,
 * or nothing that reads as a value at all.
 * @param {string} rest the line from just past the flag to its end
 * @returns {{shape: 'value', value: string}
 *   | {shape: 'unclear', why: string} | {shape: 'named'}}
 */
function following(rest) {
  const tail = rest.replace(/^[ \t]+/, '');
  if (tail.startsWith('"')) {
    const end = tail.indexOf('"', 1);
    if (end === -1) return { shape: 'unclear', why: 'its value opens a quote that never closes on this line' };
    return { shape: 'value', value: tail.slice(1, end) };
  }
  // An unquoted placeholder. The value is real and the scan cannot read it.
  if (tail.startsWith('<') || tail.startsWith('{')) {
    return { shape: 'unclear', why: 'its value is an unquoted placeholder' };
  }
  if (tail === '') return { shape: 'unclear', why: 'nothing follows it on this line' };
  // A backtick, a word, a comma: the flag is being NAMED, not passed a value.
  return { shape: 'named' };
}

/**
 * Every text-transport issue in one prose surface.
 *
 * @param {string} surface root-relative POSIX path, as self-verify reports it
 * @param {string} text the surface's contents
 * @param {ReadonlyArray<{surface: string, flag: string, value: string,
 *   derived: boolean, reason?: string}>} [rows]
 * @returns {{kind: string, file: string, detail: string}[]}
 */
export function textTransportIssues(surface, text, rows = TEXT_TRANSPORT) {
  const here = rows.filter((r) => r.surface === surface);
  const issues = [];
  for (const line of text.split('\n')) {
    /** @type {{flag: string, rest: string}[]} */
    const hits = [];
    for (const m of line.matchAll(FLAG_RE)) {
      hits.push({ flag: m[0], rest: line.slice(m.index + m[0].length) });
    }
    for (const m of line.matchAll(TAG_M_RE)) {
      hits.push({ flag: '-m', rest: line.slice(m.index + m[0].length) });
    }
    for (const { flag, rest } of hits) {
      const seen = following(rest);
      if (seen.shape === 'named') continue;
      const forFlag = here.filter((r) => r.flag === flag);
      // a delimited value is matched on itself; an undelimitable one falls back to that
      // flag's rows, the register acting as the authority the scan couldn't be
      const matched = seen.shape === 'value'
        ? forFlag.filter((r) => r.value === seen.value)
        : forFlag;
      if (!matched.length) {
        issues.push(seen.shape === 'value'
          ? { kind: CODES.unregistered, file: surface,
            detail: `\`${flag} "${seen.value}"\` is classified by no row in lib/text-transport.mjs - register it as caller-derived, or out of scope with the reason, before the prose ships` }
          : { kind: CODES.unclear, file: surface,
            detail: `\`${flag}\` prescribes a value the scan cannot delimit (${seen.why}) and no register row for \`${flag}\` in this surface settles it - add the row rather than leaving the site unreadable` });
        continue;
      }
      if (matched.some((r) => r.derived)) {
        issues.push({ kind: CODES.inline, file: surface,
          detail: `\`${flag}\` still prescribes an inline value (\`${matched[0].value}\`) the register classifies caller-derived - it must reach the seam as a PATH (cadence-core/references/conventions.md states the transport)` });
      }
    }
  }
  return issues;
}
