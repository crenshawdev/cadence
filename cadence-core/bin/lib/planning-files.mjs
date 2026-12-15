// @ts-check
// planning-files.mjs - every .planning grammar lives here (REQUIREMENTS bullets, the ledgers,
// plan frontmatter, and the old ROADMAP phases a switch carries)
// a format change is one function here plus its tests, workflow prose never describes file mechanics
'use strict';

import { fenceScanner } from './text-util.mjs';

// ROADMAP.md: the `## Phases` checkbox list

const PHASE_LINE = /^- \[( |x)\] \*\*Phase (\d+(?:\.\d+)?): (.+?)\*\*(?:\s*-\s*(.*))?$/;

/** Read the unfenced ROADMAP.md checkboxes in phase order for /cad-agile. @param {string} text */
export function parseRoadmapPhases(text) {
  const lines = normalizeCrlf(text).split('\n');
  const { start, end } = sectionSpan(lines, '## Phases');
  if (start < 0) return [];
  const fenced = fenceScanner();
  const phases = [];
  for (let i = start + 1; i < end; i++) {
    if (fenced(lines[i])) continue;
    const m = lines[i].match(PHASE_LINE);
    if (m) phases.push({ n: Number(m[2]), name: m[3], desc: m[4] || '', checked: m[1] === 'x' });
  }
  return phases.sort((a, b) => a.n - b.n);
}

// phase numbers can be decimal, and an unescaped dot would match any character
/** Decimal-safe: `2.1` must not match `291`. @param {string|number} n */
export const escN = (n) => String(n).replace(/\./g, '\\.');

// REQUIREMENTS.md: the Active grammar

export const ACTIVE_BULLET = /^-\s+(?:\[[ xX]\]\s+)?\*\*([^*]+)\*\*/;

// a requirement id in both shipped forms (`PREFIX-N`, `#41`). Unanchored to scan prose, unlike isRequirementId
const REQ_ID_TOKEN = /\b[A-Z][A-Z0-9]{1,7}-\d+\b|(?:^|[^\w#])#\d+\b/;
const REQ_ID_TOKEN_G = new RegExp(REQ_ID_TOKEN.source, 'g');

// A requirement prefix must include a letter so a date cannot count as an ID.
const REQ_ID_EXACT = /^(?:(?=[A-Z0-9]{2,8}-)[A-Z0-9]*[A-Z][A-Z0-9]*-\d+|#\d+)$/;

/** Match a complete requirement ID or issue number. @param {string} id @returns {boolean} */
export function isRequirementId(id) {
  return REQ_ID_EXACT.test(id);
}

/** Locate the numbered detail sections outside fences. @param {string[]} lines @param {string|number} n @returns {Array<{start: number, end: number}>} */
export function phaseDetailSpans(lines, n) {
  const head = new RegExp(`^### Phase ${escN(n)}:(?: .*)?\\r?$`);
  const fenced = fenceScanner();
  const spans = [];
  let open = -1;
  for (let i = 0; i < lines.length; i++) {
    if (fenced(lines[i])) continue;
    if (open >= 0 && /^#{1,3} /.test(lines[i])) { spans.push({ start: open, end: i }); open = -1; }
    if (open < 0 && head.test(lines[i])) open = i;
  }
  if (open >= 0) spans.push({ start: open, end: lines.length });
  return spans;
}

/** Read the first matching ROADMAP.md detail block. @param {string} body @param {string|number} phase @returns {string|null} */
function phaseDetailBlock(body, phase) {
  const lines = body.split('\n');
  const [span] = phaseDetailSpans(lines, phase);
  return span ? lines.slice(span.start, span.end).join('\n') : null;
}

// Accept both plain and bold success criteria headings.
const CRITERIA_HEADING = /^(?:\*\*Success Criteria:\*\*|Success Criteria:)[ \t]*$/im;

/**
 * A phase's success criteria as its ROADMAP detail block lists them: the numbered items under either heading spelling, up to the
 * next heading, with an item's indented lines joined to it. Fenced lines are dropped first, or a fenced example's items get read.
 * @param {string} text the ROADMAP.md bytes @param {string|number} phase @returns {string[]}
 */
export function phaseCriteriaItems(text, phase) {
  const block = phaseDetailBlock(normalizeCrlf(String(text || '')), phase);
  if (block === null) return [];
  const fenced = fenceScanner();
  const defenced = block.split('\n').filter((line) => !fenced(line)).join('\n');
  const heading = defenced.match(CRITERIA_HEADING);
  if (!heading || heading.index === undefined) return [];
  /** @type {string[]} */
  const items = [];
  let open = false;
  for (const line of defenced.slice(heading.index + heading[0].length).split('\n').slice(1)) {
    const item = /^\s*\d+\.\s+(.*\S)/.exec(line);
    if (item) { items.push(item[1]); open = true; }
    else if (open && /^\s+\S/.test(line)) items[items.length - 1] += ` ${line.trim()}`;
    else if (line.trim() !== '') break;
    else open = false;
  }
  return items;
}

/**
 * The `### Task <n>: <name>` headings in one plan's bytes, in file order.
 * Anchored to the heading level the plan template writes, so a `## Tasks` heading or a `#### ` sub-bullet isn't a task.
 * A line inside a fenced block is no heading.
 * @param {string} text @returns {string[]} the task titles
 */
export function planTaskTitles(text) {
  // a fenced line is blanked, not dropped, so a fenced `### Task` example is no task and the rest reads as before
  const fenced = fenceScanner();
  const open = normalizeCrlf(String(text || '')).split('\n').map((l) => (fenced(l) ? '' : l)).join('\n');
  return [...open.matchAll(/^### Task\s+[\d.]+\s*:?\s*(.*)$/gm)].map((m) => m[1].trim());
}

/** Every requirement-id token in `s`, its leading delimiter stripped. */
export function idTokensIn(s) {
  return [...s.matchAll(REQ_ID_TOKEN_G)].map((m) => m[0].slice(m[0].search(/[A-Z#]/)));
}

// recall corpus snippets for BM25. A missing section is data, not a throw; template placeholders are skipped

/**
 * One `## Heading` section's body, cut at the next `## ` outside a fence, or null when the heading is absent outside
 * one. Both ends come from `sectionSpan`: a `## build output` line in a fenced block neither ends the section nor
 * counts as its heading. A present empty section is "", never null, which parseContextDecisions's fallback rests on.
 * @param {string} text @param {string} heading
 * @returns {string|null}
 */
function sectionBody(text, heading) {
  // parse only: none of the callers writes the text back, the condition `normalize` sets, so CRLF reads as its LF twin
  const lines = normalize(text).split('\n');
  const { start, end } = sectionSpan(lines, `## ${heading}`);
  return start < 0 ? null : lines.slice(start + 1, end).join('\n');
}

/** Collect nonempty bullets and skip template placeholders. @param {string} body @returns {string[]} */
function bulletSnippets(body) {
  const out = [];
  for (const line of body.split('\n')) {
    const m = line.match(/^-\s+(.*)$/);
    if (!m) continue;
    const raw = m[1].trim();
    if (!raw || raw.startsWith('None') || raw.startsWith('<')) continue;
    out.push(raw);
  }
  return out;
}

/** Read the What shipped bullets from a task record for recall. @param {string} text @returns {string[]} */
export function parseTaskRecordSnippets(text) {
  const body = sectionBody(text, 'What shipped');
  return body ? bulletSnippets(body) : [];
}

/** Capture kinds map to these section names by position. */
export const CAPTURE_WALK_SECTIONS = Object.freeze(['Todos', 'Seeds', 'Notes']);

/** Match a leading phase tag in an archived capture, with an optional version and label. */
const CAPTURE_PHASE_TAG = /^\((?:v\d+(?:\.\d+)*\s)?phase (\d+(?:\.\d+)?)(?:,[^)]*)?\)\s*/;

/** Read capture bullets for /cad-agile, marking checked items as closed. @param {string} text @returns {Array<{text:string, phase?:number}>} */
export function parseCaptureSnippets(text) {
  const out = [];
  for (const heading of CAPTURE_WALK_SECTIONS) {
    const body = sectionBody(text, heading);
    if (!body) continue;
    for (const line of body.split('\n')) {
      const m = line.match(/^-\s+(.*)$/);
      if (!m) continue;
      let raw = m[1].trim();
      if (!raw) continue;
      const box = raw.match(/^\[([ xX])\]\s*/);
      const closed = box ? box[1] !== ' ' : false;
      if (box) raw = raw.slice(box[0].length);
      /** @type {number|undefined} */
      let phase;
      raw = raw.replace(CAPTURE_PHASE_TAG, (whole, n) => {
        // won't round-trip: no phase, and the tag stays in the text so the bullet keeps its bytes
        if (String(Number(n)) !== n) return whole;
        phase = Number(n);
        return '';
      });
      out.push({ text: closed ? `[closed] ${raw}` : raw, ...(phase !== undefined ? { phase } : {}) });
    }
  }
  return out;
}

/** Read durable decisions for /cad-why, falling back to Decisions only if the durable heading is absent. @param {string} text @returns {string[]} */
export function parseContextDecisions(text) {
  const durable = sectionBody(text, 'Durable decisions');
  const body = durable === null ? sectionBody(text, 'Decisions') : durable;
  if (!body) return [];
  const out = [];
  for (const line of body.split('\n')) {
    if (/^- D-\d+(?:\.\d+)?\b/.test(line)) out.push(line.replace(/^- /, ''));
  }
  return out;
}

// An ARCHIVE.md row starts with a phase file path in backticks followed by its text.
const ARCHIVE_ROW = /^- `(phases\/(\d+(?:\.\d+)?)\/(?:SUMMARY|UAT|CONTEXT)\.md)`: (.*)$/;

/** A column-0 `## ` heading opens a milestone section; its label is the rest. */
const ARCHIVE_SECTION = /^## (.*)$/;

/** Read ARCHIVE.md rows under their milestone headings for /cad-why. @param {string} text @returns {Array<{text: string, source: string, phase: number, label: string, origin: string}>} */
export function parseArchiveRows(text) {
  const out = [];
  /** @type {string|null} */
  let label = null;
  for (const line of normalize(text).split('\n')) {
    const h = line.match(ARCHIVE_SECTION);
    if (h) { label = h[1].trim(); continue; }
    if (label === null) continue;
    const m = line.match(ARCHIVE_ROW);
    if (!m) continue;
    if (String(Number(m[2])) !== m[2]) continue;
    // Keep the label separate because it can contain a slash.
    out.push({ text: m[3], source: `${label}/${m[1]}`, phase: Number(m[2]), label, origin: m[1] });
  }
  return out;
}

/** One line, whitespace runs around a newline collapsed to a space, null and undefined as ''. */
const flat = (v) => String(v ?? '').replace(/\s*\n+\s*/g, ' ').trim();

// FILED.md: the recall pointer a filed issue leaves behind
// cmdRecall reads no forge, so a finding routed to the tracker would drop out of the corpus
// accepted issues only: a declined title mirrored here would bring back the pile of declined findings
// a pointer, not the finding: no body, just enough to find the issue again
// its own file because CAPTURE.md and ARCHIVE.md both have to stay byte-unchanged

/**
 * One filed row: a column-0 `- `, an ISO date, the provider, the repository slug, the fingerprint token, a colon,
 * a space, then the title to end of line. Everything before the `: ` is constrained, so the title can carry a colon,
 * backtick or pipe with no escaping rule.
 * `unconfirmed` marks a create nobody could confirm: a timeout kill can follow a forge that already made the issue.
 * The row is written anyway so a retry reads "don't file this again". It sits before the colon because that side is
 * grammar, and a marker in the title is one a title could forge.
 */
const FILED_ROW = /^- (\d{4}-\d{2}-\d{2}) ([a-z]+) (\S+) ([0-9a-f]+)( unconfirmed)?: (.*)$/;

/**
 * The preamble an empty FILED.md starts with. It names the one writer and one reader because a human finding
 * the file has no other way to learn that. No column-0 `## ` heading, so nothing in it reads as anything else.
 */
const FILED_PREAMBLE = `# Filed: issues this repository's gates opened

Written by \`issue-filing.mjs file\` when a gate's finding is ACCEPTED and filed
on the tracker, read by \`planning.mjs recall\` beside CAPTURE.md. One \`- \` row
per filed issue: the date, the provider, the repository slug, the finding's
(file, claim) fingerprint and the issue's title. No finding body - a row is a
pointer to an issue, not a copy of it, and NOTHING here is a queue. A declined
finding is never written here; its record is a row in DECLINED.md beside this
file, which is deliberately outside the recall corpus. A line that is not a row
is skipped, so a note added here mints no recall entry.

A row carrying the word \`unconfirmed\` before its colon is a create this
repository could not confirm landed - the forge may hold that issue and may not.
It is kept so a later fire does not file the same finding twice; delete the row
once you have looked, and nothing else here is unverified.
`;

/**
 * The preamble an empty DECLINED.md starts with, same shape rules as FILED_PREAMBLE: a `# ` title, no `## ` heading.
 * A decline has to persist or the gate asks the same question on every fire. It used to persist as a labelled
 * issue on the forge, which put every refusal on a public board and made the tracker unreadable as a statement
 * of real work. The fingerprint is all the dedup needs, so it lives here and the forge never hears of it.
 */
const DECLINED_PREAMBLE = `# Declined: findings this repository said no to

Written by \`issue-filing.mjs file\` when a gate's finding is DECLINED, read by
\`issue-filing.mjs unfixed\` as the set it must never ask about again. Same row
grammar as FILED.md: the date, the provider, the repository slug, the finding's
(file, claim) fingerprint and its title.

NOT part of the recall corpus and not a queue. \`planning.mjs recall\` reads
CAPTURE.md, ARCHIVE.md, the task records and FILED.md by explicit path, and
this file is deliberately absent from that list - a decline is a closed
question, and putting closed questions in front of a planner is the
accumulation the corpus rules exist to prevent. Query it, do not load it.

A line that is not a row is skipped, so a human note added here changes nothing
the seam reads.
`;

/** The same two on the agile path, which spells its ledgers in lowercase and keeps neither CAPTURE.md nor ARCHIVE.md. */
export const AGILE_FILED_PREAMBLE = FILED_PREAMBLE.replace(' beside CAPTURE.md', '').replace('DECLINED.md', 'declined.md');
export const AGILE_DECLINED_PREAMBLE = DECLINED_PREAMBLE.replace('CAPTURE.md, ARCHIVE.md, the task records', 'the task records')
  .replaceAll('FILED.md', 'filed.md');

/**
 * FILED.md rows in document order, as the `{text, source}` shape cmdRecall builds its corpus from.
 * `text` is the title alone, the only part a query shares words with: date, provider and slug would dilute the score.
 * Skip notes and blank titles.
 * An `unconfirmed` row carries `unconfirmed: true`; the field is absent on a confirmed row, not `false`.
 * @param {string} text
 * @returns {Array<{text: string, source: string, provider: string, slug: string,
 *   fingerprint: string, date: string, unconfirmed?: true}>}
 */
export function parseFiledRows(text) {
  return parseRows(text, 'FILED.md');
}

/**
 * DECLINED.md rows in document order, the same shape parseFiledRows answers with: a decline row is a filed
 * row written to a different file because it means the opposite thing.
 * The consumer is `issue-filing.mjs unfixed`, which wants `fingerprint` alone. `text` and `source` ride along
 * because the shape is shared, not because this file is a recall source.
 * It accepts `unconfirmed` too, since that's one grammar read by two functions. Nothing writes the flag here
 * (see appendDeclinedRow), and refusing it on this file alone would be a second grammar to keep in step.
 * @param {string} text
 * @returns {Array<{text: string, source: string, provider: string, slug: string,
 *   fingerprint: string, date: string, unconfirmed?: true}>}
 */
export function parseDeclinedRows(text) {
  return parseRows(text, 'DECLINED.md');
}

/** The shared body of both parsers. @param {string} text @param {string} source */
function parseRows(text, source) {
  /** @type {Array<{text: string, source: string, provider: string, slug: string,
   *   fingerprint: string, date: string, unconfirmed?: true}>} */
  const out = [];
  for (const line of normalize(text).split('\n')) {
    const m = line.match(FILED_ROW);
    if (!m) continue;
    const title = m[6].trim();
    if (!title) continue;
    out.push({ text: title, source, date: m[1], provider: m[2],
      slug: m[3], fingerprint: m[4], ...(m[5] ? { unconfirmed: true } : {}) });
  }
  return out;
}

/**
 * Land one filed row at the end of FILED.md `text`. Empty text gets FILED_PREAMBLE first. No I/O, never throws.
 * Flatten each field so the entire row fits on one line.
 * A row that doesn't fit the grammar is refused by returning the text unchanged: this file's own parser couldn't
 * read it back.
 * `unconfirmed: true` writes the marker before the colon; absent means confirmed, same bytes as before.
 * The fingerprint dedup doesn't live here: mirrorFiled reads "returned its input" as "the grammar said no".
 *
 * @param {string} text
 * @param {{date: string, provider: string, slug: string, fingerprint: string,
 *   title: string, unconfirmed?: boolean}} row
 * @param {string} [preamble]
 * @returns {string}
 */
export function appendFiledRow(text, row, preamble = FILED_PREAMBLE) {
  return appendRow(text, row, preamble);
}

/**
 * Land one declined row at the end of DECLINED.md `text` and return the new text. Same discipline as
 * appendFiledRow (flatten on write, refuse a row the parser couldn't read back) because it's the same grammar.
 * It never sets `unconfirmed`: that records a create whose outcome nobody could determine, and no create
 * precedes a decline, so there's no ambiguous remote write to describe. The shared parser still reads the
 * word, one grammar and not a per-file dialect.
 *
 * @param {string} text
 * @param {{date: string, provider: string, slug: string, fingerprint: string, title: string}} row
 * @param {string} [preamble]
 * @returns {string}
 */
export function appendDeclinedRow(text, row, preamble = DECLINED_PREAMBLE) {
  return appendRow(text, row, preamble);
}

/** The shared body of both appenders.
 * @param {string} text @param {any} row @param {string} preamble */
function appendRow(text, row, preamble) {
  const r = row && typeof row === 'object' ? row : /** @type {any} */ ({});
  const line = `- ${flat(r.date)} ${flat(r.provider)} ${flat(r.slug)} `
    + `${flat(r.fingerprint)}${r.unconfirmed === true ? ' unconfirmed' : ''}: ${flat(r.title)}`;
  if (!FILED_ROW.test(line)) return typeof text === 'string' ? text : '';
  const base = typeof text === 'string' ? text : '';
  if (!base.trim()) return `${preamble}\n${line}\n`;
  return `${base}${base.endsWith('\n') ? '' : '\n'}${line}\n`;
}

/** Find the first level-two heading outside a code fence. @param {string[]} lines @returns {number} */
export function sectionBound(lines) {
  const fenced = fenceScanner();
  for (let i = 0; i < lines.length; i++) {
    if (fenced(lines[i])) continue;
    if (/^## /.test(lines[i])) return i;
  }
  return -1;
}

/**
 * Both ends of one `## ` section as absolute indices into `lines`: `{start, end}`, the heading's own line and the
 * next `## ` after it (or `lines.length`). Both are -1 when the heading doesn't occur outside a fence.
 *
 * One scanner, one walk, on purpose: a fence-blind `findIndex` took a fenced example of the heading in an earlier
 * section for the real one, and the scan resumed from there read the closing fence as an opener and swallowed every
 * later heading (CAPTURE.md lost `## Seeds` and `## Notes`). A fence-blind start can't be fixed by a fence-aware end.
 * @param {string[]} lines @param {string} heading
 * @returns {{start: number, end: number}}
 */
export function sectionSpan(lines, heading) {
  const fenced = fenceScanner();
  let start = -1;
  for (let i = 0; i < lines.length; i++) {
    // fed every line in order and never restarted, so the fence state at `start` is the whole document's
    if (fenced(lines[i])) continue;
    if (start < 0) {
      if (lines[i].trim() === heading) start = i;
      continue;
    }
    if (/^## /.test(lines[i])) return { start, end: i };
  }
  return { start, end: start < 0 ? -1 : lines.length };
}

// PLAN.md frontmatter: the `requirements: [..]` and `files: [..]` grammar

/**
 * @typedef {{line: number, code: string, text: string}} Issue
 */

/** Strip a leading BOM and normalize CRLF and bare CR to LF. @param {string} text */
export function normalize(text) {
  const noBom = text.charCodeAt(0) === 0xFEFF ? text.slice(1) : text;
  return noBom.replace(/\r\n/g, '\n').replace(/\r/g, '\n');
}

/** Strip a leading BOM and normalize CRLF while preserving bare CR, so a lone-CR file stays unparseable. @param {string} text */
function normalizeCrlf(text) {
  const noBom = text.charCodeAt(0) === 0xFEFF ? text.slice(1) : text;
  return noBom.replace(/\r\n/g, '\n');
}

/** Trim and truncate an offending line to 120 chars with a trailing `...`. */
export function issueText(line) {
  const t = line.trim();
  return t.length > 120 ? `${t.slice(0, 120)}...` : t;
}

/** A task line's declared-file item, normalized: backticks dropped, one trailing parenthetical cut, trimmed. */
export const normalizeTaskItem = (/** @type {string} */ raw) =>
  raw.replace(/`/g, '').replace(/\s*\(.*\)\s*$/, '').trim();

/**
 * Scan a frontmatter value left to right tracking quote state: a quote opens a span when none is open and closes it
 * on the matching quote. An unquoted `#` ends the value there, with no `# ` vs `#x` rule, quoting decides: both
 * `requirements: #TODO fill this in` and `requirements: #41` scan to empty, and `"#41"` is data. Right-trimmed.
 * Ending inside a quote span yields `unterminated-quote` and an empty value, and callers mustn't fall through to
 * another arm on it: an apostrophe that never closes (`files: [src/it's-a-file.md]`) has no honest item
 * boundary, so yielding nothing beats a half-read.
 * @param {string} s @returns {{value: string, code: string|null}}
 */
function scanValue(s) {
  let quote = null;
  let cut = s.length;
  for (let idx = 0; idx < s.length; idx++) {
    const c = s[idx];
    if (quote) { if (c === quote) quote = null; continue; }
    if (c === '"' || c === "'") { quote = c; continue; }
    if (c === '#') { cut = idx; break; }
  }
  if (quote) return { value: '', code: 'unterminated-quote' };
  return { value: s.slice(0, cut).replace(/\s+$/, ''), code: null };
}

/**
 * Resolve one comment-stripped, trimmed candidate (list element, block-item payload or key remainder).
 *
 * A leading quote ends the value at the next same quote, none found gives `['unterminated-quote']`. Otherwise it
 * ends at the first whitespace, so an unquoted value can't contain a space; a non-whitespace rest pushes
 * `trailing-value-content` with the value still standing: parse, then diagnose.
 * `residual-quote` fires on a value with a backslash (the only way `files: ["a\"]` shows) or the quote that wrapped it.
 * Not a bare "contains a quote" test: it would fire on the grammar's own apostrophe path.
 * @param {string} raw @returns {{value: string, codes: string[]}}
 */
function resolveValue(raw) {
  if (!raw) return { value: '', codes: [] };
  const codes = [];
  const quoted = raw[0] === '"' || raw[0] === "'";
  let value, rest;
  if (quoted) {
    const q = raw[0];
    const close = raw.indexOf(q, 1);
    if (close === -1) return { value: '', codes: ['unterminated-quote'] };
    value = raw.slice(1, close);
    rest = raw.slice(close + 1);
  } else {
    const ws = raw.search(/\s/);
    if (ws === -1) { value = raw; rest = ''; }
    else { value = raw.slice(0, ws); rest = raw.slice(ws); }
  }
  if (rest.trim()) codes.push('trailing-value-content');
  const residual = value.includes('\\') ||
    (quoted ? value.includes(raw[0]) : (value.includes('"') || value.includes("'")));
  if (residual) codes.push('residual-quote');
  // Report a backtick at either end and keep the value intact.
  if (value.startsWith('`') || value.endsWith('`')) {
    codes.push('backtick-wrapped-value');
  }
  return { value, codes };
}

/**
 * The four value-level codes scanValue and resolveValue raise about one value's own bytes, not the block around it.
 */
const VALUE_LEVEL_CODES = new Set([
  'unterminated-quote', 'trailing-value-content', 'residual-quote',
  'backtick-wrapped-value',
]);

/** Filter value errors by list key and keep structural errors for every key. @param {string|null} key @param {string[]} codes @returns {string[]} */
function scopeToListKeys(key, codes) {
  if (key === 'requirements' || key === 'files' || key === 'depends_on') return codes;
  return codes.filter((c) => !VALUE_LEVEL_CODES.has(c));
}

/**
 * Push one issue per distinct code, in first-occurrence order: five annotated elements in an inline list
 * report `trailing-value-content` once for the line, not five times.
 * @param {Issue[]} issues @param {number} lineNo @param {string} lineText @param {string[]} codes
 */
function pushIssues(issues, lineNo, lineText, codes) {
  const seen = new Set();
  for (const code of codes) {
    if (seen.has(code)) continue;
    seen.add(code);
    issues.push({ line: lineNo, code, text: issueText(lineText) });
  }
}

/**
 * Split a string on commas at quote depth 0, a comma inside a quoted span is literal.
 * @param {string} s @returns {string[]}
 */
function splitDepth0(s) {
  const out = [];
  let quote = null, start = 0;
  for (let idx = 0; idx < s.length; idx++) {
    const c = s[idx];
    if (quote) { if (c === quote) quote = null; continue; }
    if (c === '"' || c === "'") { quote = c; continue; }
    if (c === ',') { out.push(s.slice(start, idx)); start = idx + 1; }
  }
  out.push(s.slice(start));
  return out;
}

/**
 * Parse an inline flow list value, already comment-stripped by scanValue and known to start with `[`. The closing `]`
 * is found at quote depth 0 by the same left-to-right scan, never a `\[(.*)\]` capture: neither the greedy nor the
 * lazy form can see quoting.
 * No closing bracket gives `['unterminated-inline-list']`; non-whitespace after it gives `trailing-inline-content`.
 * The payload splits on commas at depth 0 with no escape state, so an escaped quote still closes at the first match.
 * Element codes follow the bracket-level one, and the caller dedupes per line.
 * @param {string} value @returns {{items: string[], codes: string[]}}
 */
function parseInlineList(value) {
  let quote = null, closeIdx = -1;
  for (let idx = 1; idx < value.length; idx++) {
    const c = value[idx];
    if (quote) { if (c === quote) quote = null; continue; }
    if (c === '"' || c === "'") { quote = c; continue; }
    if (c === ']') { closeIdx = idx; break; }
  }
  if (closeIdx === -1) return { items: [], codes: ['unterminated-inline-list'] };
  const payload = value.slice(1, closeIdx);
  const trailing = value.slice(closeIdx + 1);
  const codes = trailing.trim() ? ['trailing-inline-content'] : [];
  const items = [];
  for (const raw of splitDepth0(payload)) {
    const trimmed = raw.trim();
    if (!trimmed) continue;
    const resolved = resolveValue(trimmed);
    codes.push(...resolved.codes);
    if (resolved.value) items.push(resolved.value);
  }
  return { items, codes };
}

// any column-0 `key:` line: a key's anchor, and one of the three things that end a block list
const KEY_LINE = /^([A-Za-z_][A-Za-z0-9_.-]*):(\s|$)/;
const FENCE_LINE = /^---\s*$/;
const BLANK_LINE = /^\s*$/;
const COMMENT_LINE = /^\s*#/;
// a block-list item: any indent, `-`, one or more whitespace characters (a tab counts), then the payload. An empty
// payload contributes nothing, like a comment-only item. The whitespace is required, so a bare `-` falls through to
// `unknown-line` instead of reading as an empty item. There's no indentation or nesting rule
const ITEM_LINE = /^\s*-\s+(.*)$/;
// key-shaped but with no space after the colon (`requirements:["#41"]`); KEY_LINE stays strict so a URL isn't a key
const MALFORMED_KEY_LINE = /^[A-Za-z_][A-Za-z0-9_.-]*:/;

/**
 * Where a text's leading frontmatter block opens and closes, as indices into `lines`: leading blank lines are
 * tolerated, both fences are bare `---` lines, and any other first non-blank line means no block (null).
 * `close` is -1 when the block never closes. The one locator, so no reader can disagree about where a plan's
 * frontmatter is.
 * @param {string[]} lines
 * @returns {{open: number, close: number}|null}
 */
export function frontmatterBounds(lines) {
  let open = 0;
  while (open < lines.length && BLANK_LINE.test(lines[open])) open++;
  if (open >= lines.length || !FENCE_LINE.test(lines[open])) return null;
  let close = open + 1;
  while (close < lines.length && !FENCE_LINE.test(lines[close])) close++;
  return { open, close: close < lines.length ? close : -1 };
}

/**
 * Classify every line of a plan's leading frontmatter block in one pass: each key's value list and the stray lines.
 * One pass, not one scan per key, so the structural diagnostics don't depend on which key the caller asked for.
 * A key with an empty remainder opens a block that runs to another key line, the closing fence or the end of the
 * block. Anything else is `unknown-line` and skipped, never a fourth terminator, or it would truncate a list.
 * An item with no block key open is `item-without-key` and dropped, never attached to the last key.
 * @param {string} text
 * @returns {{keys: Map<string, string[]>, issues: Issue[]}}
 */
export function parseFrontmatter(text) {
  const norm = normalize(text);
  const lines = norm.split('\n');
  const bounds = frontmatterBounds(lines);
  if (!bounds) return { keys: new Map(), issues: [] };
  const { open: i, close: j } = bounds;
  const fenceStartLine = i + 1;
  if (j === -1) {
    return {
      keys: new Map(),
      issues: [{ line: fenceStartLine, code: 'unterminated-frontmatter', text: issueText(lines[i]) }],
    };
  }

  const keys = new Map();
  const issues = [];
  /** @type {string|null} the key currently accepting block items, or null */
  let currentKey = null;

  for (let k = i + 1; k < j; k++) {
    const line = lines[k];
    const lineNo = k + 1;

    const km = line.match(KEY_LINE);
    if (km) {
      currentKey = null; // a key line always ends the prior block
      const key = km[1];
      const first = !keys.has(key);
      const remainder = line.slice(key.length + 1).trim();
      const scanned = scanValue(remainder);

      if (scanned.code) {
        pushIssues(issues, lineNo, line, scopeToListKeys(key, [scanned.code]));
        if (first) keys.set(key, []);
        continue;
      }

      const value = scanned.value;
      let items, codes = [];
      if (value.startsWith('[')) {
        const r = parseInlineList(value);
        items = r.items;
        codes = r.codes;
      } else if (value !== '') {
        const r = resolveValue(value);
        items = r.value ? [r.value] : [];
        codes = r.codes;
      } else {
        items = [];
        if (first) currentKey = key; // block-eligible, items follow
      }
      pushIssues(issues, lineNo, line, scopeToListKeys(key, codes));
      if (first) keys.set(key, items);
      continue;
    }

    if (BLANK_LINE.test(line)) continue; // skipped, never a terminator

    if (COMMENT_LINE.test(line)) {
      // a comment whose body is key-shaped earns `commented-key-line` but isn't promoted to a terminator: with the `#`
      // stripped, an ordinary prose comment (`# TODO: fill this in`) is key-shaped too, and promoting it would let
      // prose truncate a real block
      // accepted cost: `requirements:` / `- "#41"` / `# files:` / `  - src/shared.rs` still folds `src/shared.rs` into
      // `requirements`, but now with the diagnostic beside it and `choose_path` routing sequential
      const body = line.replace(/^\s*#+\s*/, '');
      if (KEY_LINE.test(body)) issues.push({ line: lineNo, code: 'commented-key-line', text: issueText(line) });
      continue; // skipped either way, never a terminator
    }

    const im = line.match(ITEM_LINE);
    if (im) {
      const scanned = scanValue(im[1]);
      if (scanned.code) {
        pushIssues(issues, lineNo, line, scopeToListKeys(currentKey, [scanned.code]));
        // this arm returns before the no-block-key diagnosis below, so it makes that call itself
        if (!currentKey) issues.push({ line: lineNo, code: 'item-without-key', text: issueText(line) });
        continue;
      }
      if (scanned.value === '') continue; // comment-only item or empty `- ` payload, not an issue
      const resolved = resolveValue(scanned.value);
      pushIssues(issues, lineNo, line, scopeToListKeys(currentKey, resolved.codes));
      if (currentKey) {
        if (resolved.value) keys.get(currentKey).push(resolved.value);
      } else {
        // no block key open: the item is diagnosed and dropped, never attached to the latest key
        issues.push({ line: lineNo, code: 'item-without-key', text: issueText(line) });
      }
      continue;
    }

    if (MALFORMED_KEY_LINE.test(line)) {
      // key-shaped at column 0 but missing the whitespace after its colon (`requirements:["#41"]`): names the real
      // repair instead of the generic `unknown-line`. KEY_LINE stays strict, relaxing it would parse a bare
      // `http://example.com` as key `http`
      issues.push({ line: lineNo, code: 'malformed-key-line', text: issueText(line) });
      continue;
    }

    // not an item, comment, blank or key: recorded and skipped, and an active block carries on
    issues.push({ line: lineNo, code: 'unknown-line', text: issueText(line) });
  }

  return { keys, issues };
}

/**
 * Read one frontmatter key as a string list plus the pass's issues: every structural issue whatever key it sits
 * under, and the value-level four only where the owner is `requirements:`, `files:` or `depends_on:` (scopeToListKeys,
 * applied at the push sites). A thin selector over parseFrontmatter.
 * @param {string} text @param {string} key
 * @returns {{items: string[], issues: Issue[]}}
 */
export function readFrontmatterList(text, key) {
  const { keys, issues } = parseFrontmatter(text);
  return { items: keys.get(key) ?? [], issues };
}

/** Whether a plan marks itself `main_tree: true`: a task must work outside a worktree, so its story builds in the main tree. @param {string} text */
export function planMainTree(text) {
  return readFrontmatterList(text, 'main_tree').items[0] === 'true';
}
