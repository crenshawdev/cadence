// @ts-check
// agile-backlog.mjs - the one ordered backlog's shape, its validated read, its counter and its order edits (D-11, D-15, D-26)
// takes no lock: every write, and every read a write depends on, runs inside the agile folder's one lock, which the caller holds
// the record library builds on this one to edit the order inside its own locked writes, so nothing here may reach back to it
'use strict';

import { lstatSync, readFileSync } from 'node:fs';
import { dirname } from 'node:path';
import { itemId, itemIdNumber, validEpicId, validItemId, validStoryId } from './agile-paths.mjs';
import { isRequirementId } from './planning-files.mjs';
import { atomicWrite, makeDir } from './planning-store.mjs';

/**
 * order: what's waiting, top first, each an item ID or a story ID. items: every item record, cut ones too, so a number is never used twice.
 * @typedef {{id: string, title: string, kind: string, text: string}} SpineDecision a design's decision, kept whole so nothing later needs the design folder (D-08)
 * @typedef {{id: string, name: string, epic: string, done_when: string[], outcome: string, requirements: string[], spine_decisions: SpineDecision[]}} Item
 * @typedef {{order: string[], items: Item[]}} Backlog
 * @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused
 * @typedef {{to: 'top' | number} | {before: string} | {after: string}} Placement
 */

const TOP_FIELDS = ['order', 'items'];
const ITEM_FIELDS = ['id', 'name', 'epic', 'done_when', 'outcome', 'requirements', 'spine_decisions'];
const DECISION_FIELDS = ['id', 'title', 'kind', 'text'];

/** What a list of requirement IDs holds wrong, or null. @param {unknown} v @returns {string | null} */
export function requirementsProblem(v) {
  return Array.isArray(v) && v.every((x) => typeof x === 'string' && isRequirementId(x)) ? null : 'must be a list of requirement IDs';
}

/** What a list of spine decisions holds wrong, or null: each is an object of exactly the four text fields. @param {unknown} v @returns {string | null} */
export function decisionsProblem(v) {
  const ok = (/** @type {unknown} */ d) => plain(d) && Object.keys(/** @type {object} */ (d)).length === DECISION_FIELDS.length
    && DECISION_FIELDS.every((k) => typeof (/** @type {Record<string, unknown>} */ (d))[k] === 'string');
  return Array.isArray(v) && v.every(ok) ? null : 'must be a list of decisions, each holding exactly id, title, kind and text as text';
}

/** A backlog file's item written before epic intake has none of the design fields; each reads as empty (D-08). @param {unknown} rec the parsed file, filled in place */
export function fillItems(rec) {
  if (plain(rec) && Array.isArray(/** @type {any} */ (rec).items)) {
    for (const it of /** @type {any} */ (rec).items) {
      if (!plain(it)) continue;
      if (!('outcome' in it)) it.outcome = '';
      if (!('requirements' in it)) it.requirements = [];
      if (!('spine_decisions' in it)) it.spine_decisions = [];
    }
  }
  return rec;
}

/** @param {string} detail @param {string} [reason] @returns {Refused} */
const no = (detail, reason = 'invalid-record') => ({ ok: false, reason, detail });

/** @param {unknown} v */
const plain = (v) => typeof v === 'object' && v !== null && !Array.isArray(v);

/** What a backlog read as `rec` holds wrong, or null. @param {unknown} rec @returns {string | null} */
export function backlogProblem(rec) {
  if (!plain(rec)) return 'is not a JSON object';
  const top = /** @type {Record<string, unknown>} */ (rec);
  for (const k of Object.keys(top)) if (!TOP_FIELDS.includes(k)) return `has a field it shouldn't: ${k}`;
  for (const k of TOP_FIELDS) if (!(k in top)) return `lacks the field ${k}`;
  const { order, items } = top;
  if (!Array.isArray(items)) return 'field items must be a list';
  if (!Array.isArray(order)) return 'field order must be a list';
  const held = new Set();
  for (const it of items) {
    if (!plain(it)) return 'field items holds something that is not a JSON object';
    const r = /** @type {Record<string, unknown>} */ (it);
    for (const k of Object.keys(r)) if (!ITEM_FIELDS.includes(k)) return `an item has a field it shouldn't: ${k}`;
    for (const k of ITEM_FIELDS) if (!(k in r)) return `an item lacks the field ${k}`;
    if (!validItemId(r.id)) return `an item's id ${JSON.stringify(r.id)} is not an item ID like BL-1`;
    if (typeof r.name !== 'string') return `${r.id} field name must be text`;
    if (r.epic !== '' && !validEpicId(r.epic)) return `${r.id} field epic must be an epic ID like E-02, or empty`;
    if (!Array.isArray(r.done_when) || !r.done_when.every((x) => typeof x === 'string')) return `${r.id} field done_when must be a list of text`;
    if (typeof r.outcome !== 'string') return `${r.id} field outcome must be text`;
    const wrong = requirementsProblem(r.requirements) ? `${r.id} field requirements ${requirementsProblem(r.requirements)}`
      : decisionsProblem(r.spine_decisions) ? `${r.id} field spine_decisions ${decisionsProblem(r.spine_decisions)}` : null;
    if (wrong) return wrong;
    if (held.has(r.id)) return `lists ${r.id} twice in items`;
    held.add(r.id);
  }
  const seen = new Set();
  for (const e of order) {
    if (!validItemId(e) && !validStoryId(e)) return `order holds ${JSON.stringify(e)}, which is neither an item ID nor a story ID`;
    if (seen.has(e)) return `order lists ${e} twice`;
    seen.add(e);
    if (validItemId(e) && !held.has(e)) return `order names ${e}, which no item record holds`;
  }
  return null;
}

/**
 * The backlog at `file`: a missing file is an empty backlog, and anything that isn't a valid one is refused naming the file.
 * @param {string} file @returns {{ok: true, backlog: Backlog} | Refused}
 */
export function readBacklog(file) {
  let st;
  try { st = lstatSync(file); } catch (e) {
    if (/** @type {any} */ (e)?.code === 'ENOENT') return { ok: true, backlog: { order: [], items: [] } };
    return no(`${file} can't be read: ${/** @type {any} */ (e)?.message}`);
  }
  if (!st.isFile()) return no(`${file} is a link or folder, not a backlog`);
  let rec;
  try { rec = fillItems(JSON.parse(readFileSync(file, 'utf8'))); } catch (e) {
    return no(`${file} isn't JSON: ${/** @type {any} */ (e)?.message}`);
  }
  const bad = backlogProblem(rec);
  return bad ? no(`${file} ${bad}`) : { ok: true, backlog: /** @type {Backlog} */ (rec) };
}

/** @param {string} file @param {Backlog} backlog */
export function writeBacklog(file, backlog) {
  makeDir(dirname(file));
  atomicWrite(file, `${JSON.stringify(backlog, null, 2)}\n`);
}

/** The next item's ID: one more than the highest number in items, cut items included; null when that number isn't a safe integer, so no ID is reused or spelled in exponent form. @param {Backlog} backlog @returns {string | null} */
export function nextItemId(backlog) {
  let top = 0;
  for (const it of backlog.items) top = Math.max(top, itemIdNumber(it.id) ?? 0);
  return Number.isSafeInteger(top + 1) ? itemId(top + 1) : null;
}

/**
 * The backlog with a new item at the bottom, and the item; refused when the counter can't advance.
 * @param {Backlog} backlog @param {{name: string, epic: string, done_when: string[], outcome?: string, requirements?: string[], spine_decisions?: SpineDecision[]}} fields the design fields default to empty
 * @returns {{backlog: Backlog, item: Item} | Refused}
 */
export function addItem(backlog, fields) {
  const id = nextItemId(backlog);
  if (id === null) return no('the backlog holds an item number too large to count past, so no new item can be numbered', 'counter-exhausted');
  const item = {
    id, name: fields.name, epic: fields.epic, done_when: fields.done_when,
    outcome: fields.outcome ?? '', requirements: fields.requirements ?? [], spine_decisions: fields.spine_decisions ?? [],
  };
  return { backlog: { order: [...backlog.order, item.id], items: [...backlog.items, item] }, item };
}

/**
 * An old-path todo as an item's name and outcome: a leading "(backlog)" tag comes off, the name is the first sentence, cut at a word near
 * 100 characters when longer, and the outcome keeps the whole text. Mechanical; a todo that is only the tag keeps its text.
 * @param {string} todo @returns {{name: string, outcome: string}}
 */
export function captureItem(todo) {
  const whole = todo.replace(/^\s*\(backlog\)\s*/i, '').trim() || todo;
  let name = (/^.*?[.!?](?=\s|$)/s.exec(whole)?.[0] ?? whole).replace(/\.$/, '').replace(/\s+/g, ' ') || whole;
  if (name.length > 100) {
    const cut = name.lastIndexOf(' ', 100);
    name = `${name.slice(0, cut > 50 ? cut : 100).trimEnd()}…`;
  }
  return { name, outcome: whole };
}

/** The backlog with a story at the bottom of the order (D-12). @param {Backlog} backlog @param {string} entry @returns {Backlog} */
export function appendEntry(backlog, entry) {
  return { order: [...backlog.order, entry], items: backlog.items };
}

/** The backlog with a story at the top of the order. @param {Backlog} backlog @param {string} entry @returns {Backlog} */
export function prependEntry(backlog, entry) {
  return { order: [entry, ...backlog.order], items: backlog.items };
}

/** The backlog without these entries, those it lists; the rest keep their order. @param {Backlog} backlog @param {string[]} entries @returns {Backlog} */
export function removeEntries(backlog, entries) {
  return { order: backlog.order.filter((e) => !entries.includes(e)), items: backlog.items };
}

/**
 * The backlog with one listed entry, an item or a story, replaced in its place by the story IDs, in their order; a split lists the story's own ID first. `items` stays as it was, since a cut item's record stays (D-11).
 * @param {Backlog} backlog @param {string} item @param {string[]} stories @returns {{ok: true, backlog: Backlog} | Refused}
 */
export function cutEntry(backlog, item, stories) {
  const at = backlog.order.indexOf(item);
  if (at < 0) return no(`${item} is not in the backlog's order, so it is already cut or unknown`, 'not-listed');
  return { ok: true, backlog: { order: [...backlog.order.slice(0, at), ...stories, ...backlog.order.slice(at + 1)], items: backlog.items } };
}

/**
 * The backlog with one listed entry moved: to the top, to a 1-based position, or just before or after another listed entry.
 * @param {Backlog} backlog @param {string} entry @param {Placement} where @returns {{ok: true, backlog: Backlog} | Refused}
 */
export function moveEntry(backlog, entry, where) {
  const { order } = backlog;
  if (!order.includes(entry)) return no(`${entry} is not in the backlog's order`, 'unknown-entry');
  const rest = order.filter((e) => e !== entry);
  let at;
  if ('to' in where) {
    const n = where.to;
    if (n === 'top') at = 0;
    else if (!Number.isInteger(n) || n < 1 || n > order.length) return no(`position ${n} is not between 1 and ${order.length}, the length of the order`, 'bad-position');
    else at = n - 1;
  } else {
    const target = 'before' in where ? where.before : where.after;
    if (target === entry) return no(`${entry} can't be moved next to itself`, 'bad-target');
    const i = rest.indexOf(target);
    if (i < 0) return no(`${target} is not in the backlog's order`, 'unknown-target');
    at = 'before' in where ? i : i + 1;
  }
  return { ok: true, backlog: { order: [...rest.slice(0, at), entry, ...rest.slice(at)], items: backlog.items } };
}

/** Are the entries `a` and `b` list in the same relative order? Both are filtered to what the other holds first. @param {string[]} a @param {string[]} b */
const sameRelativeOrder = (a, b) => {
  const [x, y] = [a.filter((e) => b.includes(e)), b.filter((e) => a.includes(e))];
  return x.every((e, i) => e === y[i]);
};

/**
 * Merge done-when edits against the base. A colliding new sprint item takes the next free number past the
 * highest either side holds. Order: the spine's order, less any base entry the other side took out, then the other side's new entries in its own order. The spine is the
 * side that rearranged the base's entries, and the release side when both or neither did. Numbers decide, never content. The three backlogs are read as valid already.
 * @param {Backlog} base @param {Backlog} release @param {Backlog} sprint
 * @returns {{ok: true, backlog: Backlog, renumbered: {from: string, to: string}[]} | Refused}
 */
export function combineBacklogs(base, release, sprint) {
  const inBase = new Map(base.items.map((it) => [it.id, it.done_when]));
  const inSprint = new Map(sprint.items.map((it) => [it.id, it.done_when]));
  const items = [];
  for (const it of release.items) {
    const before = inBase.get(it.id);
    const next = inSprint.get(it.id);
    if (!before || !next || JSON.stringify(next) === JSON.stringify(before) || JSON.stringify(next) === JSON.stringify(it.done_when)) {
      items.push(it);
    } else if (JSON.stringify(it.done_when) === JSON.stringify(before)) {
      items.push({ ...it, done_when: next });
    } else {
      return no(`both branches changed the done-when lines of ${it.id} differently`, 'records-collision');
    }
  }
  const taken = new Set(release.items.map((it) => it.id));
  let top = 0;
  for (const it of [...base.items, ...release.items, ...sprint.items]) top = Math.max(top, itemIdNumber(it.id) ?? 0);
  /** @type {Map<string, string>} */
  const renamed = new Map();
  const added = [];
  for (const it of sprint.items.filter((x) => !inBase.has(x.id))) {
    let id = it.id;
    if (taken.has(id)) {
      top += 1;
      if (!Number.isSafeInteger(top)) return no('the backlog holds an item number too large to count past, so the sprint\'s new item can\'t be numbered', 'counter-exhausted');
      id = itemId(top);
      renamed.set(it.id, id);
    }
    added.push({ ...it, id });
  }
  const named = (/** @type {string} */ e) => renamed.get(e) ?? e;
  const theirs = sprint.order.map(named);
  const spineIsSprint = sameRelativeOrder(base.order, release.order) && !sameRelativeOrder(base.order, theirs);
  const [spine, other] = spineIsSprint ? [theirs, release.order] : [release.order, theirs];
  const out = new Set(base.order.filter((e) => !release.order.includes(e) || !theirs.includes(e)));
  const order = spine.filter((e) => !out.has(e));
  for (const e of other) if (!out.has(e) && !order.includes(e)) order.push(e);
  const backlog = { order, items: [...items, ...added] };
  const bad = backlogProblem(backlog);
  if (bad) return no(`the combined backlog ${bad}`);
  return { ok: true, backlog, renumbered: [...renamed].map(([from, to]) => ({ from, to })) };
}
