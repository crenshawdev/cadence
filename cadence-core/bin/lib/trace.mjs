// @ts-check
// trace.mjs - the one writer and reader of `.planning/records/trace.jsonl`, the record of what a run did.
// The correlation id is derived from disk, never minted: producers are one-shot processes with no state.
// Writes append, because a read-modify-write would lose events under parallel dispatch.
// It never throws or speaks on a stream, since a record of a decision can't change the decision.
'use strict';

import {
  closeSync, lstatSync, openSync, readFileSync, readSync, statSync,
} from 'node:fs';
import { appendFile, recordsPath } from './planning-store.mjs';
import { ROTATION_EVENT, rotateJsonl } from './jsonl-rotation.mjs';
import { recordsReady } from './project-state.mjs';

export const TRACE_FILE = 'trace.jsonl';

/** Fixed on purpose: a second rotation evicts it, so disk stays at twice `MAX_TRACE_BYTES`. Nothing reads it. */
export const ROTATED_TRACE_FILE = 'trace.1.jsonl';

/**
 * Derived from `ROTATED_TRACE_FILE`, with the `trace.` prefix `siblings()` in the trace tests filters on.
 * A separate file because the claim is a hard link, so the record's own mtime moves on every append.
 */
export const ROTATION_CLAIM_FILE = `${ROTATED_TRACE_FILE}.claim`;

// the read hook's old record and its rotation residue: no longer written, still ignored so an existing one stays out of git
export const READS_FILE = 'reads.jsonl';
export const ROTATED_READS_FILE = 'reads.1.jsonl';
export const READS_CLAIM_FILE = `${ROTATED_READS_FILE}.claim`;
export const READS_ROTATE_TEMP_FILE = `${READS_FILE}.rotate`;
export const READS_EVICT_TEMP_FILE = `${ROTATED_READS_FILE}.evict`;

/** At or over this, `renderTrace` reports `capped` so a full record isn't read as a complete one. */
export const MAX_TRACE_BYTES = 1048576;

/** A family outside this list is refused at the seam. */
export const FAMILIES = ['lifecycle', 'outcome'];


export const ANCHOR = 'phase_start';


/**
 * The last line of the record a rotation creates, so a reader can say a cut happened instead of inferring it.
 * It takes the carried anchor's `corr` and `phase`, so it files under the run that was cut.
 */
export const ROTATION = ROTATION_EVENT;

/**
 * A lifecycle event with no `phase` that marks a cycle boundary: a phase-scoped read and `correlationId` both start
 * after the newest one, so this cycle's phase 1 isn't summed with the last cycle's. A record without one reads as
 * one span.
 */
export const CYCLE = 'cycle_boundary';

/** @param {string} planningRoot */
export function tracePath(planningRoot) {
  return recordsPath(planningRoot, TRACE_FILE);
}

/**
 * Derived from `ROTATED_TRACE_FILE` so the `.gitignore` rule names what the writer makes.
 * @param {string} planningRoot
 */
export function rotatedTracePath(planningRoot) {
  return recordsPath(planningRoot, ROTATED_TRACE_FILE);
}

/**
 * Same as `rotatedTracePath`, for the claim sidecar.
 * @param {string} planningRoot
 */
export function rotationClaimPath(planningRoot) {
  return recordsPath(planningRoot, ROTATION_CLAIM_FILE);
}

/**
 * `1` and `"1"` are the same worker, and a role-named one keys like a plan number.
 * @param {any} v
 */
export function key(v) {
  return v === undefined || v === null ? '' : String(v);
}

/**
 * Every line of the trace file, or null when it can't be read. Absence is data here.
 * Capped at `MAX_TRACE_BYTES` because a synchronous read of a huge file would hang `/cad-progress --trace`.
 * It reads the head, not the tail: the oldest events are the ones a cut can spare.
 * @param {string} planningRoot
 * @returns {string[]|null}
 */
function readLines(planningRoot) {
  const file = tracePath(planningRoot);
  try {
    if (statSync(file).size <= MAX_TRACE_BYTES) {
      return readFileSync(file, 'utf8').split('\n');
    }
  } catch {
    return null;
  }
  // over the cap: read the head and drop the last element, a partial line or an empty string
  try {
    const buf = Buffer.alloc(MAX_TRACE_BYTES);
    const fd = openSync(file, 'r');
    let read = 0;
    try { read = readSync(fd, buf, 0, MAX_TRACE_BYTES, 0); } finally { closeSync(fd); }
    const lines = buf.subarray(0, read).toString('utf8').split('\n');
    lines.pop();
    return lines;
  } catch {
    return null;
  }
}

/**
 * The newest `lifecycle` event called `name` (any, for null) that `want` accepts, and its line index, or null. Walks
 * backwards, a line that isn't a JSON object is skipped. A `lifecycle` event called `stop` ends the walk with null.
 * @param {string[]} lines
 * @param {string|null} name
 * @param {(e: any) => boolean} [want]
 * @param {string} [stop]
 * @returns {{e: any, at: number}|null}
 */
function newestLifecycle(lines, name, want, stop) {
  for (let i = lines.length - 1; i >= 0; i--) {
    const line = lines[i].trim();
    if (!line) continue;
    let e;
    try { e = JSON.parse(line); } catch { continue; }
    if (!e || typeof e !== 'object' || Array.isArray(e)) continue;
    if (stop !== undefined && e.family === 'lifecycle' && e.event === stop) return null;
    if (e.family !== 'lifecycle' || (name !== null && e.event !== name)) continue;
    if (want && !want(e)) continue;
    return { e, at: i };
  }
  return null;
}

/**
 * True when the record's newest `CYCLE` marker has no event carrying a `phase` after it, so a cycle-opening add
 * needs no second one. Phase-less lines after it, a close's `/cad-suggest` say, don't move the boundary.
 * An unreadable record or one with no marker answers false.
 * @param {string} planningRoot
 * @returns {boolean}
 */
export function cycleBoundaryIsNewest(planningRoot) {
  const lines = readLines(planningRoot);
  if (lines === null) return false;
  for (let i = lines.length - 1; i >= 0; i--) {
    let e;
    try { e = JSON.parse(lines[i]); } catch { continue; }
    if (!e || typeof e !== 'object' || Array.isArray(e)) continue;
    if (e.family === 'lifecycle' && e.event === CYCLE) return true;
    if (key(e.phase) !== '') return false;
  }
  return false;
}

/**
 * The per-phase correlation id, derived and never stored.
 * `ownSha` lets the anchor event derive its own id, or the first `phase_start` gets the bare form and the rest
 * the sha form.
 * @param {string} planningRoot
 * @param {any} phase
 * @param {string} [ownSha] the sha of the anchor event being written right now
 * @returns {string}
 */
export function correlationId(planningRoot, phase, ownSha) {
  const p = key(phase);
  if (typeof ownSha === 'string' && ownSha) return `${p}-${ownSha}`;
  const lines = readLines(planningRoot);
  if (lines === null) return p;
  // the newest anchor wins, so a re-run of a phase gets a new id; an anchor behind a cycle marker is the last
  // cycle's, and readEvents drops it at the same line (D-22), or the re-arm cap misses the rearm it just wrote
  const found = newestLifecycle(lines, ANCHOR, (e) => key(e.phase) === p, CYCLE);
  return found && typeof found.e.sha === 'string' && found.e.sha ? `${p}-${found.e.sha}` : p;
}


/**
 * One event, in the fixed key order `{corr, phase, ts, family, event, ...}`.
 * @param {string} planningRoot
 * @param {any} event
 * @returns {Record<string, any>}
 */
function renderEvent(planningRoot, event) {
  const { phase, family, event: name, corr, ts, ...rest } = event;
  const isAnchor = family === 'lifecycle' && name === ANCHOR;
  return {
    corr: typeof corr === 'string' && corr
      ? corr
      : correlationId(planningRoot, phase, isAnchor ? rest.sha : undefined),
    phase,
    ts: typeof ts === 'string' && ts ? ts : new Date().toISOString(),
    family,
    event: name,
    ...rest,
  };
}

/**
 * The marker a cut would write, and where the carried tail begins.
 * One builder for `freshRecord` and the size arm in `appendEvent`, so the reserve can't drift from what gets
 * written.
 * `carried_bytes` seals the generation: `rotateTrace` uses it to find bytes a late writer left in the old
 * inode.
 * @param {string} text the whole record a cut would carry away
 * @returns {{lines: string[], at: number, corr: string, marker: string}} `at` is the anchor's index, `-1` with none
 */
function rotationMarker(text) {
  const lines = text.split('\n');
  const found = newestLifecycle(lines, ANCHOR);
  const at = found ? found.at : -1;
  // the id the run was already writing, read off the anchor; re-deriving would answer about the post-cut file
  const anchorCorr = !found ? '' : typeof found.e.corr === 'string' && found.e.corr ? found.e.corr : key(found.e.phase);
  const anchorPhase = found ? found.e.phase : undefined;
  // same key order as `renderEvent`; `phase` is undefined with no anchor and drops out of the JSON
  const marker = `${JSON.stringify({
    corr: anchorCorr,
    phase: anchorPhase,
    ts: new Date().toISOString(),
    family: 'lifecycle',
    event: ROTATION,
    file: ROTATED_TRACE_FILE,
    carried_bytes: Buffer.byteLength(text),
  })}\n`;
  return { lines, at, corr: anchorCorr, marker };
}

/**
 * The body of a rotation's fresh record: the newest `phase_start` line and everything after it, then the
 * marker.
 * Carrying the anchor matters: without it the run in flight derives `<phase>` while its earlier events have
 * `<phase>-<sha>`, lookups miss, and the one-re-arm cap fails open.
 * Over the bound it drops post-anchor lines oldest-first, only ones under another `corr`; a line under the
 * anchor's own id belongs to the run in flight.
 * If even that doesn't fit the tail is carried anyway. Refusing brings back write-death, and the next append
 * just rotates again.
 * @param {string} text the whole record being carried away
 * @param {number} reserve bytes the fresh file owes beyond this content
 * @returns {string}
 */
function freshRecord(text, reserve) {
  const { lines, at, corr: anchorCorr, marker } = rotationMarker(text);
  if (at < 0) return marker;
  const owed = reserve + Buffer.byteLength(marker);

  /** @type {{text: string, bytes: number, mine: boolean, dropped: boolean}[]} */
  const kept = [];
  let total = 0;
  for (let i = at; i < lines.length; i++) {
    const line = lines[i];
    if (!line.trim()) continue;
    // a line with no readable `corr` joins no run, so dropping it costs no run anything
    let mine = true;
    if (i > at) {
      mine = false;
      try {
        const e = JSON.parse(line);
        mine = !!e && typeof e === 'object' && !Array.isArray(e) && key(e.corr) === anchorCorr;
      } catch { /* not this run's */ }
    }
    const bytes = Buffer.byteLength(line) + 1;
    kept.push({ text: line, bytes, mine, dropped: false });
    total += bytes;
  }

  for (let i = 1; i < kept.length && total + owed >= MAX_TRACE_BYTES; i++) {
    if (kept[i].mine) continue;
    kept[i].dropped = true;
    total -= kept[i].bytes;
  }
  const survivors = kept.filter((l) => !l.dropped).map((l) => l.text);
  return survivors.length ? `${survivors.join('\n')}\n${marker}` : marker;
}

/**
 * The offset the newest rotation marker in `text` sealed its generation at, or null for no seal.
 * Newest marker decides; a non-numeric or negative seal is no seal, so a hand-edited line can't aim a read.
 * @param {string} text
 * @returns {number|null}
 */
function sealedAt(text) {
  const found = newestLifecycle(text.split('\n'), ROTATION);
  const at = found && found.e.carried_bytes;
  return typeof at === 'number' && Number.isFinite(at) && at >= 0 ? at : null;
}

/**
 * Claim the record, swap in a fresh one carrying the run in flight, and hand the old one to `ROTATED_TRACE_FILE`.
 * @param {string} planningRoot
 * @param {number} reserve bytes the fresh file owes beyond the carried tail
 * Exported so a test can reach the losing arm, which `appendEvent` can't (it re-stats).
 * @returns {{rotated: boolean, reason?: string, shortfall?: number|null}}
 * `reason` only where the rotation failed outright; losing the claim is `{rotated:false}`. `shortfall` is the
 * bytes the rescue couldn't carry from the destroyed generation, `null` when unknown.
 */
export function rotateTrace(planningRoot, reserve) {
  return rotateJsonl({
    file: tracePath(planningRoot), sibling: rotatedTracePath(planningRoot), claim: rotationClaimPath(planningRoot),
    max: MAX_TRACE_BYTES, carry: true, renameFallback: true,
    fresh: ({ carried, reserve: owed }) => freshRecord(carried, owed),
    sealOf: (_sibling, carried) => sealedAt(carried),
  }, reserve);
}

/**
 * Append one event. Never throws or writes to a stream: a trace that can't be written must leave its caller's
 * envelope byte-identical.
 * A symlinked trace is refused with `reason:'symlinked-trace'`, the append would follow it out of the tree; a symlinked
 * records folder with `reason:'symlinked-records'`, it would carry the record out the same way.
 * A planning directory with no valid state file is `reason:'no-valid-state'`, and nothing is written there: a seam
 * can't convert a project, and a log landing in `records/` first would block the main session's conversion.
 * Size isn't a refusal: at `MAX_TRACE_BYTES` the record rotates and the append lands. What's left is
 * `oversized-event` (a single line that reaches the bound alone) and a failed rotation's code.
 * @param {string} planningRoot
 * @param {any} event `{phase, family, event, ...fields}`
 * @returns {{written: boolean, reason?: string, corr?: string}}
 */
export function appendEvent(planningRoot, event) {
  if (!event || typeof event !== 'object' || Array.isArray(event)) {
    return { written: false, reason: 'bad-event' };
  }
  // unconverted or damaged is hands off until the main session stamps it; a link is refused before anything joins it
  const records = recordsReady(planningRoot);
  if (records.ok === false) return { written: false, reason: records.reason };
  const file = tracePath(planningRoot);

  // `lstat` classifies the link itself, ahead of the size stat: a redirected trace is refused at any size
  try {
    if (lstatSync(file).isSymbolicLink()) return { written: false, reason: 'symlinked-trace' };
  } catch { /* ENOENT is the first write; the size stat reports the rest */ }

  // rendered first: the size arm fires when the file plus this line would reach the bound
  let line;
  let corr;
  try {
    const rendered = renderEvent(planningRoot, event);
    corr = rendered.corr;
    line = `${JSON.stringify(rendered)}\n`;
  } catch (e) {
    return { written: false, reason: (e && e.code) || 'unrenderable-event' };
  }
  const pending = Buffer.byteLength(line);

  // the bound is enforced before the write, and rotates instead of refusing: a record at the bound used to
  // refuse every writer forever.
  // Rotation lives here and nowhere else, since every writer reaches the record through this function.
  let size = null;
  try {
    size = statSync(file).size;
  } catch (e) {
    const code = e && e.code;
    if (code !== 'ENOENT') return { written: false, reason: code || 'stat-failed' };
  }
  if (size !== null && size + pending >= MAX_TRACE_BYTES) {
    // reserve the marker, not just the pending line: an event that fit alone but not beside the marker rotated
    // and landed a record over its bound.
    // Measured, never a constant: the marker embeds the anchor's `corr` and `phase`, and `phase` arrives
    // unvalidated.
    // Size arm only, the ordinary append must not gain a read.
    // A line that reaches the bound alone is refused, not rotated: rotating would throw the record away for an
    // event that still wouldn't fit.
    let owed = 0;
    try { owed = Buffer.byteLength(rotationMarker(readFileSync(file, 'utf8')).marker); }
    catch { /* unreadable here means the rotation will fail on its own */ }
    if (pending + owed >= MAX_TRACE_BYTES) return { written: false, reason: 'oversized-event' };
    const rot = rotateTrace(planningRoot, pending);
    // losing the claim isn't a failure, someone else made the room; only a failed rotation carries a reason
    if (rot.reason) return { written: false, reason: rot.reason };
  }

  try {
    appendFile(file, line);
  } catch (e) {
    return { written: false, reason: (e && e.code) || 'append-failed' };
  }
  return { written: true, corr };
}

/**
 * @typedef {object} TraceRender
 * @property {string} file the trace file's path
 * @property {string|null} corr the phase's derived id, or null with no `--phase`
 * @property {boolean} capped true when the file is at or over MAX_TRACE_BYTES
 * @property {{file: string, ts: any}} [rotated] present only with a rotation marker; the record's, not `--phase`'s
 * @property {{lifecycle: number, outcome: number}} counts
 * @property {number} malformed lines that did not parse as JSON
 * @property {Record<string, any>[]} events
 */

/**
 * @param {string} file @param {string|null} wanted
 * @returns {TraceRender}
 */
function emptyRender(file, wanted) {
  return {
    file,
    // refined from the phase's newest anchor in pass 1; an unreadable record keeps the bare phase key
    corr: wanted,
    capped: false,
    counts: { lifecycle: 0, outcome: 0 },
    malformed: 0,
    events: [],
  };
}

// pass 1: the record's lines, parsed, scoped to the phase and counted; false when there is no record to read
/** @param {string} planningRoot @param {string|null} wanted @param {TraceRender} out */
function readEvents(planningRoot, wanted, out) {
  try {
    out.capped = statSync(out.file).size >= MAX_TRACE_BYTES;
  } catch { /* absent or unreadable, the read below handles it */ }

  const lines = readLines(planningRoot);
  if (lines === null) return false;

  /** @type {any} the newest rotation marker in the record, or null for never */
  let rotated = null;
  /** @type {any} the requested phase's newest anchor, or null for none */
  let anchor = null;

  // pass 1: parse, scope, count. Accounting is pass 2 because the repair between them has to see later events
  for (const raw of lines) {
    const line = raw.trim();
    if (!line) continue;
    let e;
    try { e = JSON.parse(line); } catch { out.malformed++; continue; }
    if (!e || typeof e !== 'object' || Array.isArray(e)) { out.malformed++; continue; }
    // before the phase filter: a rotation cut every phase's events, so this describes the record, like `capped`
    if (e.family === 'lifecycle' && e.event === ROTATION) rotated = e;
    // also before it, and only with a phase: a cycle boundary drops what the phase gathered so far, anchor included,
    // while an unscoped read keeps the whole record and counts the marker like any lifecycle line
    if (wanted !== null && e.family === 'lifecycle' && e.event === CYCLE) {
      out.events = [];
      for (const f of FAMILIES) out.counts[f] = 0;
      anchor = null;
      continue;
    }
    if (wanted !== null && key(e.phase) !== wanted) continue;
    if (e.family === 'lifecycle' && e.event === ANCHOR) anchor = e;
    out.events.push(e);
    if (Object.prototype.hasOwnProperty.call(out.counts, e.family)) out.counts[e.family]++;
  }

  // named as this reader reaches the sibling, not as the marker spells it: a hand-edited `file` could say anything
  if (anchor && typeof anchor.sha === 'string' && anchor.sha) out.corr = `${wanted}-${anchor.sha}`;

  if (rotated) out.rotated = { file: rotatedTracePath(planningRoot), ts: rotated.ts };
  return true;
}

// pass 2: repair pre-anchor events at read time only. /cad-plan's review writes outcomes before /cad-execute
// writes the anchor, so one phase carries two ids.
// A bare event goes to the first `phase_start` of its phase at or after it, forward where `correlationId`
// scans back: a reader has the whole file, a writer doesn't.
// Nothing is written back, so the file stays append-only. An event following a bare anchor keeps its id, or
// the next run's outcomes would join the last run's (`anchoredBare`).
/** @param {TraceRender} out */
function repairCorr(out) {
  /** @type {boolean[]} */
  const anchoredBare = new Array(out.events.length).fill(false);
  {
    /** @type {Map<string, boolean>} phase -> the most recent preceding anchor is bare */
    const lastAnchorBare = new Map();
    for (let i = 0; i < out.events.length; i++) {
      const e = out.events[i];
      const p = key(e.phase);
      if (e.family === 'lifecycle' && e.event === ANCHOR) {
        lastAnchorBare.set(p, !(typeof e.sha === 'string' && e.sha));
      } else if (lastAnchorBare.get(p)) {
        anchoredBare[i] = true;
      }
    }
  }
  /** @type {Map<string, string>} phase -> the id of the next anchor at or after here */
  const nextAnchor = new Map();
  for (let i = out.events.length - 1; i >= 0; i--) {
    const e = out.events[i];
    const p = key(e.phase);
    if (e.family === 'lifecycle' && e.event === ANCHOR) {
      // a sha-less anchor derives the bare form, so it still shadows later anchors for the events before it
      nextAnchor.set(p, typeof e.sha === 'string' && e.sha ? `${p}-${e.sha}` : p);
    } else if (!anchoredBare[i] && typeof e.corr === 'string' && e.corr === p && nextAnchor.has(p)) {
      e.corr = /** @type {string} */ (nextAnchor.get(p));
    }
  }
}

/**
 * Read the trace in line order and scope it to one phase. An absent file renders empty, never an error.
 * @param {string} planningRoot
 * @param {any} [phase] restrict to one phase
 * @returns {TraceRender}
 */
export function renderTrace(planningRoot, phase) {
  const file = tracePath(planningRoot);
  const wanted = phase === undefined || phase === null ? null : key(phase);
  const out = emptyRender(file, wanted);
  if (readEvents(planningRoot, wanted, out)) repairCorr(out);
  return out;
}
