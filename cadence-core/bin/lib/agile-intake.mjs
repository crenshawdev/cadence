// @ts-check
// agile-intake.mjs - adds one epic and its rough backlog items in one locked, all-or-nothing write (D-18, D-19, D-20, D-27)
// agile.mjs only dispatches here; the epic file and backlog.json go down together through the record library's journal
'use strict';

import { readdirSync } from 'node:fs';
import { addItem, decisionsProblem, requirementsProblem } from './agile-backlog.mjs';
import { backlogFile, epicFile, epicsDir } from './agile-paths.mjs';
import { EPIC_FIELDS, moveOldCaptures, readBacklogOrSeed, recordProblem, underAgileLock, writeTogether } from './agile-records.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */

const EPIC_KEYS = ['name', 'outcome', 'items'];
const ITEM_KEYS = ['name', 'done_when', 'outcome', 'requirements', 'spine_decisions'];
const ITEM_REQUIRED = ['name', 'done_when'];
const EPIC_FOLDER = /^E-(\d{2,})$/;

/** @param {string} detail @returns {Refused} */
const no = (detail) => ({ ok: false, reason: 'invalid', detail });

/** @param {unknown} v */
const plain = (v) => typeof v === 'object' && v !== null && !Array.isArray(v);

/** @param {unknown} v */
const text = (v) => typeof v === 'string';

/**
 * What a payload holds wrong, or null: an unknown or missing field, an empty name, no item, or a field of the wrong kind.
 * @param {unknown} input @returns {string | null}
 */
function payloadProblem(input) {
  if (!plain(input)) return 'the payload is not a JSON object';
  const top = /** @type {Record<string, any>} */ (input);
  for (const k of Object.keys(top)) if (!EPIC_KEYS.includes(k)) return `the payload has a field that isn't set here: ${k}`;
  for (const k of EPIC_KEYS) if (!(k in top)) return `the payload lacks the field ${k}`;
  if (!text(top.name) || top.name.trim() === '') return 'the epic name must be text that is not empty';
  if (!text(top.outcome)) return 'the epic outcome must be text';
  if (!Array.isArray(top.items) || top.items.length === 0) return 'the payload needs at least one item';
  for (const [i, it] of top.items.entries()) {
    const at = `item ${i + 1}`;
    if (!plain(it)) return `${at} is not a JSON object`;
    for (const k of Object.keys(it)) if (!ITEM_KEYS.includes(k)) return `${at} has a field that isn't set here: ${k}`;
    for (const k of ITEM_REQUIRED) if (!(k in it)) return `${at} lacks the field ${k}`;
    if (!text(it.name) || it.name.trim() === '') return `${at} name must be text that is not empty`;
    if (!Array.isArray(it.done_when) || !it.done_when.every(text)) return `${at} field done_when must be a list of text`;
    if ('outcome' in it && !text(it.outcome)) return `${at} field outcome must be text`;
    if ('requirements' in it && requirementsProblem(it.requirements)) return `${at} field requirements ${requirementsProblem(it.requirements)}`;
    if ('spine_decisions' in it && decisionsProblem(it.spine_decisions)) return `${at} field spine_decisions ${decisionsProblem(it.spine_decisions)}`;
  }
  return null;
}

/** The next free epic ID: one past the highest E-NN folder, two digits at least (D-18); refused when the number can't advance. @param {string} agile @returns {{ok: true, id: string} | Refused} */
function nextEpicId(agile) {
  let top = 0;
  try {
    for (const name of readdirSync(epicsDir(agile))) {
      const m = EPIC_FOLDER.exec(name);
      if (m) top = Math.max(top, Number(m[1]));
    }
  } catch (e) {
    if (/** @type {any} */ (e)?.code !== 'ENOENT') return no(`${epicsDir(agile)} can't be read: ${/** @type {any} */ (e)?.message}`);
  }
  if (!Number.isSafeInteger(top + 1)) return no('the epics folder holds an epic number too large to count past, so no new epic can be numbered');
  return { ok: true, id: `E-${String(top + 1).padStart(2, '0')}` };
}

/**
 * Add one epic and its items, all or nothing. The items go at the bottom of the backlog in payload order, each naming the new epic; the epic
 * keeps the items' requirement IDs and spine decisions, each once, in the order first seen. Nothing refuses because other work is open (D-21).
 * @param {string} agile @param {unknown} input
 * @returns {{ok: true, record: Record<string, any>, items: Record<string, any>[]} | Refused}
 */
export function addEpic(agile, input) {
  const bad = payloadProblem(input);
  if (bad) return no(bad);
  const given = /** @type {{name: string, outcome: string, items: Record<string, any>[]}} */ (input);
  return underAgileLock(agile, () => {
    const migrated = moveOldCaptures(agile);
    if (migrated) return migrated;
    const made = nextEpicId(agile);
    if (made.ok === false) return made;
    const had = readBacklogOrSeed(agile);
    if (had.ok === false) return had;
    let backlog = had.backlog;
    /** @type {Record<string, any>[]} */
    const items = [];
    for (const it of given.items) {
      const added = addItem(backlog, { ...it, name: it.name, epic: made.id, done_when: it.done_when });
      if ('reason' in added) return added;
      backlog = added.backlog;
      items.push(added.item);
    }
    const requirements = [...new Set(items.flatMap((it) => it.requirements))];
    const decisions = new Map();
    for (const d of items.flatMap((it) => it.spine_decisions)) if (!decisions.has(d.id)) decisions.set(d.id, d);
    const epic = { id: made.id, name: given.name, outcome: given.outcome, status: 'open', requirements, spine_decisions: [...decisions.values()], source: '' };
    const wrong = recordProblem(epic, EPIC_FIELDS);
    if (wrong) return no(`the epic ${wrong}`);
    const written = writeTogether(agile, [
      { path: epicFile(agile, made.id), text: `${JSON.stringify(epic, null, 2)}\n` },
      { path: backlogFile(agile), text: `${JSON.stringify(backlog, null, 2)}\n` },
    ]);
    return written.ok === false ? written : { ok: /** @type {const} */ (true), record: epic, items };
  });
}
